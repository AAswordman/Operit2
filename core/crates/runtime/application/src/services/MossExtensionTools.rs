//! Local MOSS connector inventory. The caller owns peer authentication and
//! user bindings. Only the executing Core can resolve a configured MCP name.
use super::MossMemoryService;
use operit_plugin_sdk::js_sdk::results::ToolResultData;
use operit_store::{
    repository::ChatHistoryManager::MOSS_CHAT_ID,
    ExtensionStore::{ExtensionRecord, ExtensionStore},
};
use operit_tools::{
    tools::{
        mcp_runtime::{
            plugins::MCPBridge::{MCPBridge, ToolSession},
            MCPLocalServer::ServerConfig,
        },
        packTool::RuntimePackageManager::RuntimePackageManager,
        AIToolHandler::AIToolHandler,
        ToolPermissionSystem::AiPermissionMode,
    },
    ToolExecutionManager::{ToolCall, ToolExecutionManager},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[cfg(test)]
#[path = "MossExtensionToolsTests.rs"]
mod tests;

const INVALID: &str = "扩展操作或参数不在允许范围内。";
const CHANGED: &str = "MCP 服务或工具定义已变化，请重新检查连接。";
const CATALOG_ERROR: &str = "无法读取此设备上的 MCP 目录。";
const FAILED: &str = "未收到可用的 MCP 回执，请在执行设备检查服务和工具授权。";
const PRIVATE: &str = "结果含敏感信息或控制指令，已停止展示。";

use super::MossExtensions::catalog::{Input, Provider as Connector, SERVICES as CONNECTORS};

impl Input {
    fn accepts(self, args: &Value) -> bool {
        let Some(object) = args.as_object() else {
            return false;
        };
        match self {
            Self::Empty => object.is_empty(),
            Self::Query => {
                object.len() == 1
                    && args["query"].as_str().is_some_and(|text| {
                        !text.trim().is_empty()
                            && text.chars().count() <= 200
                            && !text.chars().any(char::is_control)
                            && !MossMemoryService::sensitive(text)
                    })
            }
            Self::Book => {
                object.len() == 1
                    && args["book_id"]
                        .as_u64()
                        .is_some_and(|n| (1..=u32::MAX as u64).contains(&n))
            }
            Self::Rooms => object.len() == 1 && args["action"] == "list_rooms",
        }
    }

    // MCPToolExecutor drops undeclared parameters. Never send a search that
    // could be turned into an unfiltered request by a different tool schema.
    fn compatible(self, schema: &Value) -> bool {
        if schema["type"] != "object" {
            return false;
        }
        let properties = &schema["properties"];
        let key = match self {
            Self::Empty => None,
            Self::Query if properties["query"]["type"] == "string" => Some("query"),
            Self::Book
                if matches!(
                    properties["book_id"]["type"].as_str(),
                    Some("integer" | "number")
                ) =>
            {
                Some("book_id")
            }
            Self::Rooms
                if properties["action"]["type"] == "string"
                    && properties["action"]["enum"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|a| a == "list_rooms")) =>
            {
                Some("action")
            }
            _ => return false,
        };
        schema.get("required").is_none_or(|required| {
            required.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| key.is_some() && item.as_str() == key)
            })
        })
    }
}

fn valid_server(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !matches!(id, "." | "..")
        && id
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.'))
        && !MossMemoryService::sensitive(id)
}

fn records(handler: &AIToolHandler) -> Result<Vec<ExtensionRecord>, String> {
    let storage = handler
        .getContext()
        .runtimeStorageHost
        .ok_or(CATALOG_ERROR)?;
    ExtensionStore::new(storage)
        .activeRecords("mcp")
        .map_err(|_| CATALOG_ERROR.into())
}

/// For the local settings picker only. Do not export the device's other services.
pub(super) fn servers(handler: &AIToolHandler) -> Result<Vec<String>, String> {
    let mut names: Vec<_> = records(handler)?
        .into_iter()
        .map(|entry| entry.id)
        .filter(|id| valid_server(id))
        .collect();
    names.sort();
    Ok(names)
}

/// Inspect only the stored binding. No connection and no child process.
pub(super) fn configured(handler: &AIToolHandler, id: &str) -> Result<Option<bool>, String> {
    Ok(records(handler)?.into_iter().find(|entry| entry.id == id)
        .map(|record| enabled_config(&record).is_ok()))
}

type Schemas = BTreeMap<String, Value>;

fn schemas(entries: impl IntoIterator<Item = (String, Value)>) -> Result<Schemas, String> {
    let mut tools = BTreeMap::new();
    for (name, schema) in entries {
        if name.is_empty() || tools.insert(name, schema).is_some() {
            return Err(CHANGED.into());
        }
    }
    Ok(tools)
}

fn live_tools(
    handler: &AIToolHandler,
    server: &str,
    completed: Option<&ToolSession>,
) -> Result<(ToolSession, Schemas), String> {
    let (session, tools) = MCPBridge::getInstance(&handler.getContext())
        .active_tool_catalog(server, completed)
        .ok_or_else(|| if completed.is_some() { CHANGED } else { FAILED })?;
    let signatures = schemas(tools.into_iter().map(|tool| {
        (
            tool["name"].as_str().unwrap_or_default().to_owned(),
            tool["inputSchema"].clone(),
        )
    }))?;
    Ok((session, signatures))
}

fn matching(connector: &Connector, tools: &Schemas) -> Vec<&'static str> {
    if !tools.contains_key(connector.marker) {
        return Vec::new();
    }
    connector
        .operations
        .iter()
        .filter(|(name, input)| {
            tools
                .get(*name)
                .is_some_and(|schema| input.compatible(schema))
        })
        .map(|(name, _)| *name)
        .collect()
}

fn revision(
    record: &ExtensionRecord,
    tools: &Schemas,
    connector: &Connector,
) -> Result<String, String> {
    let inputs = connector
        .operations
        .iter()
        .map(|(name, _)| (*name, tools.get(*name)))
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&(
        &record.scope,
        &record.id,
        &record.settings["server"],
        connector.id,
        inputs,
    ))
    .map_err(|_| CATALOG_ERROR)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn describe(record: &ExtensionRecord, tools: &Schemas) -> Result<Vec<Value>, String> {
    let mut result = Vec::new();
    if !valid_server(&record.id) || record.settings["server"]["disabled"] == true {
        return Ok(result);
    }
    for connector in CONNECTORS {
        let operations = matching(connector, tools);
        if !operations.is_empty() {
            result.push(json!({
                "id": connector.id, "serverId": record.id, "operations": operations,
                "revision": revision(record, tools, connector)?,
            }));
        }
    }
    Ok(result)
}

fn checked_call(
    id: &str,
    server: &str,
    operation: &str,
    args: Value,
) -> Result<(&'static Connector, ToolCall), String> {
    let connector = CONNECTORS.iter().find(|c| c.id == id).ok_or(INVALID)?;
    let (_, input) = connector
        .operations
        .iter()
        .find(|(name, _)| *name == operation)
        .ok_or(INVALID)?;
    if !valid_server(server) || !input.accepts(&args) {
        return Err(INVALID.into());
    }
    let Value::Object(args) = args else {
        return Err(INVALID.into());
    };
    Ok((
        connector,
        ToolCall {
            name: format!("{server}:{operation}"),
            parameters: args.into_iter().collect(),
        },
    ))
}

fn enabled_config(record: &ExtensionRecord) -> Result<ServerConfig, String> {
    if record.kind != "mcp" || !valid_server(&record.id) {
        return Err(CHANGED.into());
    }
    let config: ServerConfig =
        serde_json::from_value(record.settings["server"].clone()).map_err(|_| CHANGED)?;
    if config.disabled
        || (config.command.trim().is_empty()
            && config
                .url
                .as_deref()
                .is_none_or(|url| url.trim().is_empty()))
    {
        return Err(CHANGED.into());
    }
    Ok(config)
}

fn bound_record(handler: &AIToolHandler, server: &str) -> Result<ExtensionRecord, String> {
    if !valid_server(server) {
        return Err(INVALID.into());
    }
    records(handler)?
        .into_iter()
        .find(|row| row.id == server)
        .ok_or_else(|| CHANGED.into())
}

fn check_caller() -> Result<(), String> {
    // Native panels and authenticated device requests have no turn. The
    // stand-alone CLI scopes its working directory under the core:cli owner.
    if let Some(turn) = ToolExecutionManager::currentToolRuntimeContext() {
        if !turn.isStandaloneCli() && turn.callerChatId.as_deref() != Some(MOSS_CHAT_ID) {
            return Err("请从 MOSS 主对话、扩展面板或本机 CLI 查询扩展。".into());
        }
    }
    Ok(())
}

fn require_ai(handler: &AIToolHandler) -> Result<(), String> {
    check_caller()?;
    if handler
        .getToolPermissionSystem()
        .getAiPermissionMode()
        .map_err(|_| FAILED)?
        == AiPermissionMode::Disabled
    {
        return Err("执行设备已关闭 AI 工具。".into());
    }
    Ok(())
}

fn check_namespace(registry: &RuntimePackageManager, server: &str) -> Result<(), String> {
    if registry.isToolPkgContainer(server)
        || registry.isToolPkgSubpackage(server)
        || registry
            .getPackageTools(server)
            .is_some_and(|package| package.category != "MCP")
    {
        return Err("MCP 服务与其他插件同名，请在执行设备检查服务名称。".into());
    }
    Ok(())
}

/// The caller resolves the local UI grant before passing its server identifier.
/// Only this one binding may start. Validate the live offer before any tools/call.
pub(super) async fn prepare_bound(
    handler: &AIToolHandler,
    server_id: &str,
    provider: &str,
    method: &str,
) -> Result<String, String> {
    require_ai(handler)?;
    let before = bound_record(handler, server_id)?;
    let config = enabled_config(&before)?;
    let manager = handler.getOrCreatePackageManager();
    {
        let registry = manager.load();
        check_namespace(&registry, server_id)?;
    }
    RuntimePackageManager::prepareMcpPackage(&manager, server_id)
        .await
        .map_err(|_| FAILED)?;
    let current = bound_record(handler, server_id)?;
    if current.scope != before.scope || enabled_config(&current)? != config {
        return Err(CHANGED.into());
    }
    // Only inspect the selected live service. A dormant or stale inventory
    // from another server cannot affect discovery for this binding.
    let (_, signatures) = live_tools(handler, server_id, None)?;
    let directory = describe(&current, &signatures)?;
    let row = directory
        .iter()
        .find(|row| {
            row["id"] == provider
                && row["serverId"] == server_id
                && row["operations"]
                    .as_array()
                    .is_some_and(|ops| ops.iter().any(|op| op == method))
        })
        .ok_or("已绑定的 MCP 服务没有提供此操作。请在部署设备检查工具列表。")?;
    row["revision"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| CHANGED.into())
}

fn checked_record(
    handler: &AIToolHandler,
    connector: &Connector,
    server: &str,
    expected: &str,
    operation: &str,
    completed: Option<&ToolSession>,
) -> Result<(ServerConfig, ToolSession), String> {
    let record = bound_record(handler, server)?;
    let (session, tools) = live_tools(handler, server, completed)?;
    if !matching(connector, &tools).contains(&operation)
        || revision(&record, &tools, connector)? != expected
    {
        return Err(CHANGED.into());
    }
    Ok((enabled_config(&record)?, session))
}

/// Same bounded foreground AI invocation used by the model. Package calls can
/// return a pending execution receipt. Never turn it into success or resubmit.
pub(super) async fn invoke(
    handler: &AIToolHandler,
    origin: &str,
    id: &str,
    server_id: &str,
    expected: &str,
    operation: &str,
    args: Value,
) -> Result<Value, String> {
    let (connector, call) = checked_call(id, server_id, operation, args)?;
    require_ai(handler)?;
    let (config, session) = checked_record(handler, connector, server_id, expected, operation, None)?;
    {
        let manager = handler.getOrCreatePackageManager();
        let registry = manager.load();
        check_namespace(&registry, server_id)?;
    }
    // Keep MCP's native WRITE classification even for a read-only connector.
    let results = handler
        .executeBoundMcpInvocation(&call, origin)
        .await
        .map_err(|_| "无法提交扩展请求，请在执行设备检查服务状态和调用来源。")?;
    let [result] = results.as_slice() else {
        return Err(FAILED.into());
    };
    if result.toolName == call.name && !result.success && result.error.as_deref().is_some_and(|reason|
        reason.contains("Tool approval failed:") || reason == "User denied the tool execution.") {
        return Err("本次 MCP 查询未获执行批准。连接探测不授予调用权限，请在执行设备检查工具审批。".into());
    }
    if result.toolName != call.name || !result.success || result.error.is_some() {
        return Err(FAILED.into());
    }
    let ToolResultData::StringResultData(data) = &result.result else {
        return Err("尚未取得 MCP 最终结果，请在执行设备确认，未重复调用。".into());
    };
    checked_record(handler, connector, server_id, expected, operation, Some(&session))?;
    present(&data.value, &config, operation)
}

fn failed(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            value["isError"] == true
                || value["success"] == false
                || value["ok"] == false
                || value.get("error").is_some_and(|e| {
                    !e.is_null() && e.as_bool() != Some(false) && e.as_str() != Some("")
                })
                || fields
                    .iter()
                    .any(|(key, child)| key != "_meta" && failed(child))
        }
        Value::Array(items) => items.iter().any(failed),
        _ => false,
    }
}

/// MCPToolExecutor emits compact JSON metadata, then a blank line and text
/// items joined by single newlines. A structured-only reply has no separator.
fn display_body(raw: &str) -> Result<String, String> {
    let (header, content) = raw
        .split_once("\n\n")
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    let mut body = raw.to_owned();
    if let Ok(meta) = serde_json::from_str::<Value>(header) {
        if failed(&meta) {
            return Err(FAILED.into());
        }
        if meta.get("_meta").is_some()
            || meta.get("structuredContent").is_some()
            || meta.get("isError").is_some()
        {
            body = match (content, meta.get("structuredContent")) {
                (Some(text), _) => text.trim().to_owned(),
                (None, Some(Value::String(text))) => text.trim().to_owned(),
                (None, Some(value @ (Value::Object(_) | Value::Array(_)))) => value.to_string(),
                _ => return Err(FAILED.into()),
            };
        }
    }
    if body.is_empty() {
        return Err(FAILED.into());
    }
    for line in body.lines() {
        if let Ok(item) = serde_json::from_str::<Value>(line) {
            if failed(&item) || item.get("_meta").is_some() {
                return Err(FAILED.into());
            }
        }
    }
    Ok(body)
}

fn present(raw: &str, config: &ServerConfig, operation: &str) -> Result<Value, String> {
    // The preview header contains a device-local VFS path and read_file
    // instructions. Neither belongs in a peer receipt or a model prompt.
    let raw = raw.trim();
    let clipped = raw.starts_with("[MCP result preview:");
    let payload = if clipped {
        let (_, prefix) = raw.split_once("]\n\n").ok_or(FAILED)?;
        let first = prefix.lines().next().ok_or(FAILED)?.trim();
        if first.starts_with('{') && serde_json::from_str::<Value>(first).is_err() {
            return Err("MCP 的结构化结果超出预览长度，请缩小查询范围。".into());
        }
        prefix.trim()
    } else {
        raw
    };
    let body = display_body(payload)?;
    let text = body.as_str();
    // The robot's plain-text status includes its private address or relay path.
    if operation == "stackchan_status" {
        return match text {
            s if s.starts_with("✅ Stack-chan online at ")
                || s.starts_with("Stack-chan relay online=True ") =>
            {
                Ok(json!("Stack-chan 在线"))
            }
            s if s.starts_with("Stack-chan relay online=False ") => Ok(json!("Stack-chan 离线")),
            _ => Err(FAILED.into()),
        };
    }
    let secrets = config
        .bearerToken
        .iter()
        .chain(config.headers.values())
        .chain(config.env.values());
    if text.contains("[MCP result preview:")
        || text.contains("/operitapp/data/")
        || MossMemoryService::sensitive(text)
        || MossMemoryService::prompt_directive(text)
        || secrets
            .filter(|s| s.len() >= 6)
            .any(|secret| text.contains(secret.as_str()))
        || config
            .url
            .as_deref()
            .is_some_and(|url| !url.is_empty() && text.contains(url))
    {
        return Err(PRIVATE.into());
    }
    let mut preview = text.chars().take(4096).collect::<String>();
    if clipped || preview.len() < text.len() {
        preview.push_str("…");
    }
    Ok(Value::String(preview))
}
