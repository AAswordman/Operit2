use serde_json::Value;

use crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient;
use operit_host_api::HostManager::HostManager;
use operit_plugin_sdk::package::{LocalizedText, PackageTool, PackageToolParameter, ToolPackage};
use operit_tools::tools::mcp::MCPServerConfig::MCPServerConfig;
use operit_tools::tools::mcp::MCPTool::MCPTool;
use operit_tools::tools::mcp::MCPToolParameter::MCPToolParameter;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MCPPackage {
    pub serverConfig: MCPServerConfig,
    pub mcpTools: Vec<MCPTool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadResult {
    pub mcpPackage: Option<MCPPackage>,
    pub errorMessage: Option<String>,
}

impl MCPPackage {
    #[allow(non_snake_case)]
    pub async fn fromServer(context: &HostManager, serverConfig: MCPServerConfig) -> Option<MCPPackage> {
        Self::loadFromServer(context, serverConfig).await.mcpPackage
    }

    #[allow(non_snake_case)]
    pub async fn loadFromServer(context: &HostManager, serverConfig: MCPServerConfig) -> LoadResult {
        let bridgeClient = MCPBridgeClient::new(context.clone(), serverConfig.name.clone());
        if !bridgeClient.connect().await {
            return LoadResult {
                mcpPackage: None,
                errorMessage: Some(
                    bridgeClient
                        .getLastConnectionFailureDetail()
                        .unwrap_or_else(|| {
                            "Connection failed, but no detailed reason was reported.".to_string()
                        }),
                ),
            };
        }

        Self::fromToolMetadata(serverConfig, bridgeClient.getTools())
    }

    /// Builds the package view from metadata without performing synchronous network I/O.
    pub fn fromToolMetadata(serverConfig: MCPServerConfig, jsonTools: Vec<Value>) -> LoadResult {
        if jsonTools.is_empty() {
            return LoadResult {
                mcpPackage: Some(MCPPackage {
                    serverConfig,
                    mcpTools: Vec::new(),
                }),
                errorMessage: None,
            };
        }

        let mcpTools = jsonTools
            .into_iter()
            .filter_map(parseMcpTool)
            .collect::<Vec<_>>();
        LoadResult {
            mcpPackage: Some(MCPPackage {
                serverConfig,
                mcpTools,
            }),
            errorMessage: None,
        }
    }

    #[allow(non_snake_case)]
    pub fn toToolPackage(&self) -> ToolPackage {
        let tools = self
            .mcpTools
            .iter()
            .map(|mcpTool| {
                let parameters = mcpTool
                    .parameters
                    .iter()
                    .map(|mcpParam| PackageToolParameter {
                        name: mcpParam.name.clone(),
                        description: LocalizedText {
                            values: std::collections::HashMap::from([(
                                "default".to_string(),
                                mcpParam.description.clone(),
                            )]),
                        },
                        parameter_type: mcpParam.parameter_type.clone(),
                        required: mcpParam.required,
                    })
                    .collect::<Vec<_>>();
                PackageTool {
                    display: None,
                    name: mcpTool.name.clone(),
                    description: LocalizedText {
                        values: std::collections::HashMap::from([(
                            "default".to_string(),
                            mcpTool.description.clone(),
                        )]),
                    },
                    parameters,
                    script: self.generateScriptPlaceholder(&self.serverConfig.name, &mcpTool.name),
                    advice: false,
                }
            })
            .collect::<Vec<_>>();

        ToolPackage {
            name: self.serverConfig.name.clone(),
            description: LocalizedText {
                values: std::collections::HashMap::from([(
                    "default".to_string(),
                    self.serverConfig.description.clone(),
                )]),
            },
            tools,
            category: "MCP".to_string(),
            ..ToolPackage::default()
        }
    }

    #[allow(non_snake_case)]
    fn generateScriptPlaceholder(&self, serverName: &str, toolName: &str) -> String {
        format!(
            "/* MCPJS\n{{\n    \"serverName\": \"{}\",\n    \"toolName\": \"{}\",\n    \"endpoint\": \"{}\"\n}}\n*/\n// MCP tool placeholder",
            serverName, toolName, self.serverConfig.endpoint
        )
    }
}

#[allow(non_snake_case)]
fn parseMcpTool(jsonTool: Value) -> Option<MCPTool> {
    let name = jsonTool.get("name").and_then(Value::as_str)?.to_string();
    if name.is_empty() {
        return None;
    }
    let description = jsonTool
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let inputSchema = jsonTool.get("inputSchema");
    let properties = inputSchema
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object);
    let required = inputSchema
        .and_then(|schema| schema.get("required"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<std::collections::BTreeSet<_>>()
        })
        .unwrap_or_default();
    let parameters = properties
        .map(|properties| {
            properties
                .iter()
                .filter_map(|(paramName, paramObj)| {
                    let paramObject = paramObj.as_object()?;
                    Some(MCPToolParameter {
                        name: paramName.clone(),
                        description: parameter_hint(paramObj, inputSchema?),
                        parameter_type: paramObject
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("string")
                            .to_string(),
                        required: required.contains(paramName),
                        defaultValue: paramObject
                            .get("default")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(MCPTool {
        name,
        description,
        parameters,
    })
}

/// Package metadata has no nested schema slot. Keep structural constraints in the
/// model-facing description, including local definitions used by array items.
fn parameter_hint(parameter: &Value, root: &Value) -> String {
    let description = parameter["description"].as_str().unwrap_or_default();
    let mut schema = parameter.clone();
    let Some(fields) = schema.as_object_mut() else { return description.into() };
    fields.remove("description");
    fields.remove("title");
    if fields.get("type").is_some_and(Value::is_string) { fields.remove("type"); }
    if fields.is_empty() { return description.into(); }
    let mut hint = schema.to_string();
    // Include only definitions reached from this parameter, once per reference.
    let mut pending = vec![parameter];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(node) = pending.pop() {
        if hint.len() >= 3000 { break; }
        match node {
            Value::Object(map) => {
                if let Some(reference) = node["$ref"].as_str().and_then(|s| s.strip_prefix("#/")) {
                    if seen.insert(reference) {
                        if let Some(target) = root.pointer(&format!("/{reference}")) {
                            hint.push_str(&format!(" #/{reference}: {target}"));
                            pending.push(target);
                        }
                    }
                }
                pending.extend(map.values());
            }
            Value::Array(items) => pending.extend(items.iter()),
            _ => {}
        }
    }
    if let Some((end, _)) = hint.char_indices().nth(3000) {
        hint.truncate(end);
        hint.push('…');
    }
    format!("{description} JSON constraints: {hint}")
}
