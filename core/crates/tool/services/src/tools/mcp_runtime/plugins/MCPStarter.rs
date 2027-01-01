use std::collections::BTreeMap;

use serde_json::Value;

use crate::tools::mcp_runtime::plugins::MCPBridge::MCPBridge;
use crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient;
use crate::tools::mcp_runtime::MCPLocalServer::{CachedToolInfo, MCPLocalServer};
use crate::tools::PackageLoadingProgress::{
    appendPluginLoadingItemLog, ensurePluginLoadingItem, markPluginLoadingItemFailed,
    markPluginLoadingItemLoading, markPluginLoadingItemSuccess, pluginLoadingSessionActive,
    PLUGIN_LOAD_KIND_MCP,
};
use operit_host_api::HostManager::HostManager;
use operit_tools::tools::mcp::MCPManager::MCPManager;
use operit_tools::tools::mcp::MCPServerConfig::MCPServerConfig;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginInitStatus {
    SUCCESS,
    TERMINAL_SERVICE_UNAVAILABLE,
    NODEJS_MISSING,
    BRIDGE_FAILED,
    OTHER_ERROR,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartStatus {
    InProgress(String),
    Success(String),
    Error(String),
    TerminalServiceUnavailable(String),
    PnpmMissing(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerificationResult {
    pub pluginId: String,
    pub serviceName: String,
    pub isResponding: bool,
    pub responseTime: i64,
    pub details: String,
}

#[derive(Clone)]
pub struct MCPStarter {
    context: HostManager,
}

impl MCPStarter {
    /// Creates an MCP starter using host capabilities without model dependencies.
    pub fn new(context: HostManager) -> Self {
        Self { context }
    }

    /// Starts one enabled MCP server without issuing model requests.
    #[allow(non_snake_case)]
    pub async fn startPlugin<F>(&self, pluginId: &str, mut statusCallback: F) -> bool
    where
        F: FnMut(StartStatus),
    {
        self.startPluginInternal(
            pluginId,
            MCPBridgeClient::DEFAULT_SPAWN_TIMEOUT_MS,
            &mut statusCallback,
        ).await
    }

    /// Starts one enabled MCP server with a connection timeout.
    #[allow(non_snake_case)]
    pub async fn startPluginWithTimeout<F>(
        &self,
        pluginId: &str,
        timeoutMs: u64,
        mut statusCallback: F,
    ) -> bool
    where
        F: FnMut(StartStatus),
    {
        self.startPluginInternal(pluginId, timeoutMs, &mut statusCallback).await
    }

    /// Attempts every enabled server and reports aggregate failures.
    #[allow(non_snake_case)]
    pub async fn startAllDeployedPlugins(&self) -> (usize, usize, PluginInitStatus) {
        let localServer = MCPLocalServer::getInstance(&self.context).await;
        let plugins = localServer
            .getAllMCPServers()
            .await
            .into_iter()
            .filter_map(|(pluginId, config)| (!config.disabled).then_some(pluginId))
            .collect::<Vec<_>>();
        startEveryPlugin(&plugins, |pluginId| async move { self.startPlugin(&pluginId, |_| {}).await }).await
    }

    /// Applies an independent timeout to each enabled server.
    #[allow(non_snake_case)]
    pub async fn startAllDeployedPluginsWithTimeout(
        &self,
        timeoutSeconds: i32,
    ) -> (usize, usize, PluginInitStatus) {
        let localServer = MCPLocalServer::getInstance(&self.context).await;
        let plugins = localServer
            .getAllMCPServers()
            .await
            .into_iter()
            .filter_map(|(pluginId, config)| (!config.disabled).then_some(pluginId))
            .collect::<Vec<_>>();
        let timeoutMs = timeoutSeconds.max(1) as u64 * 1000;
        for pluginId in &plugins {
            reportMcpPluginQueued(pluginId, &localServer).await;
        }
        startEveryPlugin(&plugins, |pluginId| {
            let localServer = &localServer;
            async move {
            reportMcpPluginStarting(&pluginId, localServer).await;
            let mut lastError = String::new();
            let started = self.startPluginWithTimeout(&pluginId, timeoutMs, |status| {
                let message = startStatusMessage(&status);
                appendMcpPluginLog(&pluginId, &message);
                if matches!(
                    &status,
                    StartStatus::Error(_)
                        | StartStatus::TerminalServiceUnavailable(_)
                        | StartStatus::PnpmMissing(_)
                ) {
                    lastError = message;
                }
            }).await;
            if started {
                reportMcpPluginSuccess(&pluginId);
            } else {
                reportMcpPluginFailure(&pluginId, &lastError);
            }
            started
            }
        }).await
    }

    /// Reports one startup result and keeps detailed errors in the runtime owner.
    #[allow(non_snake_case)]
    async fn startPluginInternal<F>(&self, pluginId: &str, timeoutMs: u64, statusCallback: &mut F) -> bool
    where F: FnMut(StartStatus) {
        let local = MCPLocalServer::getInstance(&self.context).await;
        statusCallback(StartStatus::InProgress(format!("Starting plugin: {pluginId}")));
        match self.startConfiguredPlugin(pluginId, timeoutMs, &local).await {
            Ok(()) => {
                statusCallback(StartStatus::Success(format!("Service {pluginId} started successfully")));
                true
            }
            Err(mut error) => {
                if let Err(storageError) = local.recordStartFailure(pluginId.into()) {
                    error.push_str(&format!("; Failed to persist startup history: {storageError}"));
                }
                MCPBridge::getInstance(&self.context).recordError(pluginId, error.clone());
                statusCallback(StartStatus::Error(error));
                false
            }
        }
    }

    /// Registers the configured identity before connecting, then publishes successful discovery.
    async fn startConfiguredPlugin(&self, pluginId: &str, timeoutMs: u64, local: &MCPLocalServer) -> Result<(), String> {
        let config = local.getMCPServer(pluginId).await.ok_or_else(|| format!("MCP server not found: {pluginId}"))?;
        if config.disabled { return Err(format!("MCP server is disabled: {pluginId}")); }
        let metadata = local.getPluginMetadata(pluginId).await.ok_or_else(|| format!("Plugin info not found: {pluginId}"))?;
        let bridge = MCPBridge::getInstance(&self.context);
        let registration = if let Some(endpoint) = config.url.as_ref().filter(|url| !url.trim().is_empty()) {
            bridge.registerRemoteMcpService(pluginId.into(), endpoint.clone(), config.r#type.clone(),
                Some(metadata.description.clone()), config.bearerToken.clone(), config.headers.clone())
        } else {
            let directory = local.preparePluginRuntimeDirectory(pluginId)?;
            bridge.registerMcpService(pluginId.into(), config.command.clone(), config.args.clone(),
                Some(metadata.description.clone()), config.env.clone(), Some(directory))
        };
        if registration.get("success").and_then(Value::as_bool) != Some(true) {
            return Err(registration["error"]["message"].as_str().unwrap_or("MCP registration failed").into());
        }
        MCPManager::getInstance(self.context.clone()).registerServer(pluginId.into(), MCPServerConfig {
            name: pluginId.into(),
            endpoint: match config.url { Some(url) => url, None => format!("mcp://plugin/{pluginId}") },
            description: metadata.description, capabilities: vec!["tools".into()], extraData: BTreeMap::new(),
        });
        let client = MCPBridgeClient::new(self.context.clone(), pluginId.into());
        if !client.connectWithSpawnTimeoutMs(timeoutMs).await {
            return Err(client.getLastConnectionFailureDetail().unwrap_or_else(|| "Failed to connect to MCP service".into()));
        }
        let tools = client.getTools();
        let cachedTools = tools.iter().map(|tool| CachedToolInfo {
            name: tool["name"].as_str().unwrap_or_default().into(),
            description: tool["description"].as_str().unwrap_or_default().into(),
            inputSchema: tool.get("inputSchema").cloned().unwrap_or_else(|| serde_json::json!({})).to_string(),
            cachedAt: currentTimeMillis(),
        }).collect();
        local.recordStartSuccess(pluginId.into(), cachedTools)?;
        bridge.cacheTools(pluginId.into(), tools);
        Ok(())
    }
}

#[allow(non_snake_case)]
fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

/// Reads the configured display name for startup reporting.
async fn mcpPluginDisplayName(pluginId: &str, localServer: &MCPLocalServer) -> String {
    localServer
        .getPluginMetadata(pluginId).await
        .map(|metadata| metadata.name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| pluginId.split('/').last().unwrap_or(pluginId).to_string())
}

fn startStatusMessage(status: &StartStatus) -> String {
    match status {
        StartStatus::InProgress(message)
        | StartStatus::Success(message)
        | StartStatus::Error(message)
        | StartStatus::TerminalServiceUnavailable(message)
        | StartStatus::PnpmMissing(message) => message.clone(),
    }
}

/// Queues an MCP server in the active loading session.
async fn reportMcpPluginQueued(pluginId: &str, localServer: &MCPLocalServer) {
    if !pluginLoadingSessionActive() {
        return;
    }
    ensurePluginLoadingItem(
        pluginId,
        &mcpPluginDisplayName(pluginId, localServer).await,
        PLUGIN_LOAD_KIND_MCP,
    );
}

/// Marks an MCP server as starting in the active loading session.
async fn reportMcpPluginStarting(pluginId: &str, localServer: &MCPLocalServer) {
    if !pluginLoadingSessionActive() {
        return;
    }
    let displayName = mcpPluginDisplayName(pluginId, localServer).await;
    ensurePluginLoadingItem(pluginId, &displayName, PLUGIN_LOAD_KIND_MCP);
    markPluginLoadingItemLoading(pluginId, Some(&displayName));
}

fn appendMcpPluginLog(pluginId: &str, message: &str) {
    if !pluginLoadingSessionActive() {
        return;
    }
    appendPluginLoadingItemLog(pluginId, message);
}

fn reportMcpPluginSuccess(pluginId: &str) {
    if !pluginLoadingSessionActive() {
        return;
    }
    markPluginLoadingItemSuccess(pluginId, None);
}

fn reportMcpPluginFailure(pluginId: &str, message: &str) {
    if !pluginLoadingSessionActive() {
        return;
    }
    let failure = if message.trim().is_empty() {
        "failed"
    } else {
        message
    };
    markPluginLoadingItemFailed(pluginId, failure, message);
}

/// Attempts every queued server exactly once and summarizes the observed results.
#[allow(non_snake_case)]
async fn startEveryPlugin<F, Fut>(plugins: &[String], mut start: F) -> (usize, usize, PluginInitStatus)
where F: FnMut(String) -> Fut, Fut: std::future::Future<Output = bool> {
    let mut successCount = 0;
    for plugin in plugins {
        if start(plugin.clone()).await { successCount += 1; }
    }
    let status = if successCount == plugins.len() { PluginInitStatus::SUCCESS } else { PluginInitStatus::OTHER_ERROR };
    (successCount, plugins.len(), status)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps later servers eligible after the first server fails or times out.
    #[tokio::test]
    async fn failedServerDoesNotTruncateStartup() {
        let plugins = vec!["failed".to_string(), "ready".to_string()];
        let mut attempted = Vec::new();
        let result = startEveryPlugin(&plugins, |plugin| {
            attempted.push(plugin.to_string());
            std::future::ready(plugin == "ready")
        }).await;
        assert_eq!(attempted, plugins);
        assert_eq!(result, (1, 2, PluginInitStatus::OTHER_ERROR));
    }

    /// Reports success only when every queued server starts successfully.
    #[tokio::test]
    async fn successfulBatchReportsExactCounts() {
        let plugins = vec!["one".to_string(), "two".to_string()];
        assert_eq!(
            startEveryPlugin(&plugins, |_| std::future::ready(true)).await,
            (2, 2, PluginInitStatus::SUCCESS)
        );
        assert_eq!(
            startEveryPlugin(&plugins, |_| std::future::ready(false)).await,
            (0, 2, PluginInitStatus::OTHER_ERROR)
        );
        assert_eq!(
            startEveryPlugin(&[], |_| std::future::ready(panic!("empty batch"))).await,
            (0, 0, PluginInitStatus::SUCCESS)
        );
    }
}
