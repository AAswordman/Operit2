use std::sync::Arc;
use arc_swap::ArcSwap;

use operit_plugin_sdk::javascript::{JsPackageToolCallRequest, JsPackageToolCallResult};

use crate::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use crate::tools::ToolJsRuntime::PackageManagerJsRuntime;
use crate::tools::ToolResultDataClasses::{stringResultData, ToolResultData};
use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{
    AITool, AsyncToolExecutor, ToolAccessSpec, ToolBoundary, ToolEffect, ToolInvocationFuture,
    ToolValidationResult,
};

#[derive(Clone)]
/// Executes one SDK package through the host JavaScript and tool runtimes.
pub struct PackageToolExecutor {
    packageName: String,
    packageManager: Arc<ArcSwap<RuntimePackageManager>>,
}

impl PackageToolExecutor {
    /// Creates an executor bound to one package and the shared package runtime.
    pub fn new(
        packageName: String,
        packageManager: Arc<ArcSwap<RuntimePackageManager>>,
    ) -> Self {
        Self { packageName, packageManager }
    }

}

impl AsyncToolExecutor for PackageToolExecutor {
    /// Validates the generic namespace boundary without selecting from stale package metadata.
    #[allow(non_snake_case)]
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let parts = tool.name.split(':').collect::<Vec<_>>();
        if parts.len() != 2 || parts.iter().any(|part| part.trim().is_empty()) {
            return ToolValidationResult {
                valid: false,
                errorMessage: "Invalid package tool format. Expected 'packageName:toolName'"
                    .to_string(),
            };
        }
        if parts[0] != self.packageName {
            return ToolValidationResult {
                valid: false,
                errorMessage: format!(
                    "Package mismatch: expected {}, got {}",
                    self.packageName, parts[0]
                ),
            };
        }
        let mut names = std::collections::HashSet::new();
        for parameter in &tool.parameters {
            if !names.insert(&parameter.name) {
                return ToolValidationResult {
                    valid: false,
                    errorMessage: format!("Duplicate package tool parameter: {}", parameter.name),
                };
            }
        }
        ToolValidationResult {
            valid: true,
            errorMessage: String::new(),
        }
    }

    /// Treats every outer package invocation as a write operation requiring approval in restricted modes.
    #[allow(non_snake_case)]
    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: ToolEffect::WRITE,
            boundary: ToolBoundary::None,
        })
    }

    /// Uses the same exact SDK request dispatch for streaming and ordinary calls.
    #[allow(non_snake_case)]
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a crate::ToolExecutionManager::ToolInvocationContext) -> ToolInvocationFuture<'a> {
        let host = context.host().clone();
        let runtime = Arc::new(PackageManagerJsRuntime::new(self.packageManager.clone(), host.clone()));
        let executor = host.runtimeDependencies().js_execution_provider()
            .create_package_executor(runtime, Arc::new(host));
        let onOutput = crate::PackageExecution::PackageExecution::outputCallback();
        Box::pin(async move {
            let request = packageToolCallRequest(tool);
            vec![packageToolResult(executor.execute_package_tool_streaming(&request, onOutput).await)]
        })
    }
}

/// Converts an Operit tool invocation into the stable SDK package request.
#[allow(non_snake_case)]
fn packageToolCallRequest(tool: &AITool) -> JsPackageToolCallRequest {
    JsPackageToolCallRequest {
        tool_name: tool.name.clone(),
        parameters: tool
            .parameters
            .iter()
            .map(|parameter| (parameter.name.clone(), parameter.value.clone()))
            .collect(),
    }
}

/// Converts the stable SDK package result into the Operit tool result.
#[allow(non_snake_case)]
fn packageToolResult(result: JsPackageToolCallResult) -> ToolResult {
    let data = if result.success {
        match serde_json::from_str(&result.result).and_then(ToolResultData::fromPackageValue) {
            Ok(value) => value,
            Err(error) => return ToolResult { toolName: result.tool_name, success: false,
                result: stringResultData(""), error: Some(format!("Invalid package result JSON: {error}")) },
        }
    } else {
        // Preserve traditional text failures and only surface explicit code/retry contracts.
        match serde_json::from_str::<serde_json::Value>(&result.result) {
            Ok(mut value) if value["code"].is_string() && value["retryable"].is_boolean() => {
                value["message"] = result.error.clone().unwrap_or_default().into();
                ToolResultData::JsonResultData(crate::tools::ToolResultDataClasses::JsonResultData { value })
            }
            _ => stringResultData(result.result),
        }
    };
    ToolResult {
        toolName: result.tool_name,
        success: result.success,
        result: data,
        error: result.error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Decodes exactly the transport JSON layer and preserves every business value and key.
    #[test]
    fn package_results_decode_objects_arrays_scalars_and_json_looking_strings_once() {
        for value in [json!({"__type":"BusinessType", "nested":[null,false]}), json!([1,2]),
            json!(null), json!(false), json!(42), json!("{\"looks\":\"like JSON\"}"),
            json!({"display":"ordinary display key", "model":"ordinary model key"})] {
            let result = packageToolResult(JsPackageToolCallResult { tool_name: "example:read".into(),
                success: true, result: value.to_string(), error: None });
            assert!(result.success);
            let ToolResultData::JsonResultData(data) = result.result else { panic!("Expected structured JSON") };
            assert_eq!(data.value, value);
        }
    }

    /// Accepts an explicit presentation from any package without inspecting names or business types.
    #[test]
    fn package_presentation_keeps_display_model_and_forwarding_contract() {
        use crate::ConversationMarkupManager::ConversationMarkupManager;
        let value = json!({"$operitToolResult": {
            "display": {"path":"/third-party/file", "diffContent":"+private source"},
            "model": "Updated file: +1 line",
        }});
        let result = packageToolResult(JsPackageToolCallResult {
            tool_name: "third_party:arbitrary_name".into(), success: true,
            result: value.to_string(), error: None,
        });
        assert!(result.success);
        assert_eq!(result.result.presentationValue(), value);
        assert_eq!(result.result.toModelString(), "Updated file: +1 line");
        let renderer = operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration {
            result_renderer: operit_plugin_sdk::js_sdk::tool_display::ToolResultRenderer::FileDiff,
            ..Default::default()
        };
        let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, Some(&renderer));
        assert!(part.content.contains("private source"));
        let displayed: serde_json::Value = serde_json::from_str(&part.attributes["result_data"]).unwrap();
        assert_eq!(displayed, value["$operitToolResult"]["display"]);
        let model = &part.attributes["model_content"];
        assert!(model.contains("Updated file: +1 line"));
        assert!(!model.contains("private source"));
        assert!(!model.contains("$operitToolResult"));
    }

    /// Rejects incomplete explicit contracts while accepting empty, null, and structured model values.
    #[test]
    fn package_presentation_is_strict_and_preserves_explicit_empty_values() {
        for model in [json!(""), json!(null), json!({"changed":1}), json!([false, 0])] {
            let result = packageToolResult(JsPackageToolCallResult {
                tool_name: "example:operation".into(), success: true,
                result: json!({"$operitToolResult":{"display":"large display", "model":model}}).to_string(), error: None,
            });
            assert!(result.success);
            assert_eq!(result.result.modelData().toBusinessValue(), model);
        }
        for value in [json!({"$operitToolResult":{"display":"missing model"}}),
            json!({"$operitToolResult":null}),
            json!({"$operitToolResult":{"display":"x","model":"y"},"extra":true})] {
            let result = packageToolResult(JsPackageToolCallResult {
                tool_name: "example:operation".into(), success: true,
                result: value.to_string(), error: None,
            });
            assert!(!result.success);
        }
    }

    /// Rejects a broken transport result explicitly instead of guessing an alternative representation.
    #[test]
    fn malformed_package_result_is_an_explicit_failure() {
        let result = packageToolResult(JsPackageToolCallResult { tool_name: "example:read".into(),
            success: true, result: "invalid JSON".into(), error: None });
        assert!(!result.success);
        assert!(result.error.unwrap().starts_with("Invalid package result JSON:"));
        assert_eq!(result.result.toString(), "");
    }

    #[test]
    fn coded_failure_retains_progress_and_failure_status() {
        let result = packageToolResult(JsPackageToolCallResult {
            tool_name: "example:act".into(), success: false,
            result: json!({"code":"UI_PAUSED","retryable":true,"actions":2}).to_string(),
            error: Some("paused".into()),
        });
        assert!(!result.success);
        assert_eq!(result.result.toBusinessValue(),
            json!({"code":"UI_PAUSED","retryable":true,"actions":2,"message":"paused"}));
    }

    /// Keeps the original package error for ordinary text failures.
    #[test]
    fn package_failure_preserves_its_error() {
        let result = packageToolResult(JsPackageToolCallResult { tool_name: "example:read".into(),
            success: false, result: String::new(), error: Some("setting does not exist".into()) });
        assert!(!result.success);
        assert_eq!(result.error.as_deref(), Some("setting does not exist"));
        assert_eq!(result.result.toString(), "");
    }
}

