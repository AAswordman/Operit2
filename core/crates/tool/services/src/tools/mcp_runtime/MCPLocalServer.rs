use operit_store::ExtensionStore::ExtensionStore;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::plugins::MCPBridge::RemoteTransport;

use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_host_api::HostManager::HostManager;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

#[derive(Clone)]
pub struct MCPLocalServer {
    storePaths: RuntimeStorePaths,
    filesystem: Arc<VisualFileSystem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MCPConfig {
    #[serde(rename = "mcpServers", default)]
    pub mcpServers: BTreeMap<String, ServerConfig>,
    #[serde(rename = "pluginMetadata", default)]
    pub pluginMetadata: BTreeMap<String, PluginMetadata>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(rename = "type", default)]
    pub r#type: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(rename = "bearerToken", default)]
    pub bearerToken: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(rename = "autoApprove", default)]
    pub autoApprove: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl ServerConfig {
    /// Normalizes known remote aliases only; invalid values still fail at registration.
    fn normalize_remote_transport(&mut self) {
        if self.url.as_deref().is_some_and(|url| !url.trim().is_empty()) {
            if let Some(transport) = self.r#type.as_deref().and_then(RemoteTransport::from_name) {
                self.r#type = Some(transport.canonical_name().to_string());
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMetadata {
    pub name: String,
    pub description: String,
    #[serde(default = "unknownAuthor")]
    pub author: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
    #[serde(rename = "serverId")]
    pub serverId: String,
    #[serde(rename = "lastStartTime", default)]
    pub lastStartTime: i64,
    #[serde(rename = "lastStopTime", default)]
    pub lastStopTime: i64,
    #[serde(rename = "errorMessage", default)]
    pub errorMessage: Option<String>,
    #[serde(rename = "cachedTools", default)]
    pub cachedTools: Option<Vec<CachedToolInfo>>,
    #[serde(rename = "toolsCachedTime", default)]
    pub toolsCachedTime: i64,
}

impl ServerStatus {
    fn apply_update(
        &mut self,
        error: Option<String>,
        tools: Option<Vec<CachedToolInfo>>,
        started_at: Option<i64>,
        stopped_at: Option<i64>,
    ) {
        if started_at.is_some() || error.is_some() {
            self.errorMessage = error;
        }
        if let Some(tools) = tools {
            self.cachedTools = Some(tools);
            self.toolsCachedTime = currentTimeMillis();
        }
        if let Some(started_at) = started_at {
            self.lastStartTime = started_at;
        }
        if let Some(stopped_at) = stopped_at {
            self.lastStopTime = stopped_at;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "inputSchema", default = "emptyJsonObjectString")]
    pub inputSchema: String,
    #[serde(rename = "cachedAt", default = "currentTimeMillis")]
    pub cachedAt: i64,
}

struct SanitizedConfigResult {
    config: MCPConfig,
    removedServerIds: Vec<String>,
    removedMetadataIds: Vec<String>,
}

impl MCPLocalServer {
    #[allow(non_snake_case)]
    pub fn getInstance(context: &HostManager) -> Self {
        Self::new(
            RuntimeStorePaths::default(),
            Arc::new(context.vfs().expect("MCPLocalServer requires VFS")),
        )
    }

    /// Creates an MCP local server with explicit storage-path mapping and file host access.
    pub fn new(storePaths: RuntimeStorePaths, filesystem: Arc<VisualFileSystem>) -> Self {
        let server = Self {
            storePaths,
            filesystem,
        };
        let _ = server.ensureMcpPluginsDirectory();
        let _ = server.loadAllConfigurations();
        server
    }

    #[allow(non_snake_case)]
    /// Reloads MCP server and plugin configuration from the runtime store.
    pub fn reloadConfigurations(&self) -> Result<(), String> {
        self.loadAllConfigurations()
    }

    #[allow(non_snake_case)]
    fn loadAllConfigurations(&self) -> Result<(), String> {
        self.ensureMcpPluginsDirectory()?;
        let config = self.readMCPConfig()?;
        let sanitized = self.sanitizeMCPConfig(config, "loadAllConfigurations");
        let updatedConfig = self.autoFillMissingMetadata(sanitized.config.clone());
        if updatedConfig != sanitized.config
            || !sanitized.removedServerIds.is_empty()
            || !sanitized.removedMetadataIds.is_empty()
        {
            self.writeMCPConfig(&updatedConfig)?;
        }

        let mut status = self.readServerStatus()?;
        let mut changed = false;
        for serverId in updatedConfig.mcpServers.keys() {
            if !status.contains_key(serverId) {
                status.insert(
                    serverId.clone(),
                    ServerStatus {
                        serverId: serverId.clone(),
                        lastStartTime: 0,
                        lastStopTime: 0,
                        errorMessage: None,
                        cachedTools: None,
                        toolsCachedTime: 0,
                    },
                );
                changed = true;
            }
        }
        if changed {
            self.writeServerStatus(&status)?;
        }
        Ok(())
    }

    /// Rewrites the MCP configuration file after loading and sanitizing it.
    #[allow(non_snake_case)]
    pub fn saveMCPConfig(&self) -> Result<(), String> {
        let config = self.readMCPConfig()?;
        self.writeMCPConfig(&config)
    }

    /// Rewrites the persisted MCP server status file after loading it.
    #[allow(non_snake_case)]
    pub fn saveServerStatus(&self) -> Result<(), String> {
        let status = self.readServerStatus()?;
        self.writeServerStatus(&status)
    }

    /// Adds or replaces a command-based MCP server entry in the local config.
    #[allow(non_snake_case)]
    pub fn addOrUpdateMCPServer(
        &self,
        serverId: String,
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        disabled: bool,
        autoApprove: Vec<String>,
    ) -> Result<(), String> {
        let normalizedCommand = command.trim().to_string();
        if normalizedCommand.is_empty() {
            return Err(format!("MCP server {serverId} command cannot be empty"));
        }

        let mut config = self.readMCPConfig()?;
        config.mcpServers.insert(
            serverId,
            ServerConfig {
                command: normalizedCommand,
                args: args
                    .into_iter()
                    .filter(|item| !item.trim().is_empty())
                    .collect(),
                url: None,
                r#type: None,
                headers: BTreeMap::new(),
                bearerToken: None,
                disabled,
                autoApprove: autoApprove
                    .into_iter()
                    .filter(|item| !item.trim().is_empty())
                    .collect(),
                env: cleanEnv(env),
            },
        );
        self.writeMCPConfig(&config)
    }

    /// Adds or replaces a complete MCP server config after validation.
    #[allow(non_snake_case)]
    pub fn addOrUpdateMCPServerConfig(
        &self,
        serverId: String,
        serverConfig: ServerConfig,
    ) -> Result<(), String> {
        let Some(sanitizedServer) =
            self.sanitizeServerConfig(&serverId, serverConfig, "addOrUpdateMCPServerConfig")
        else {
            return Err(format!("MCP server {serverId} config is invalid"));
        };
        let mut config = self.readMCPConfig()?;
        config.mcpServers.insert(serverId, sanitizedServer);
        self.writeMCPConfig(&config)
    }

    /// Removes an MCP server config, metadata, status, and local plugin directory.
    #[allow(non_snake_case)]
    pub fn removeMCPServer(&self, serverId: &str) -> Result<(), String> {
        let mut config = self.readMCPConfig()?;
        config.mcpServers.remove(serverId);
        config.pluginMetadata.remove(serverId);
        self.writeMCPConfig(&config)?;
        self.removeServerStatus(serverId)?;

        let pluginDir = self.pluginDirectoryPath(serverId)?;
        let pluginEntry = self
            .filesystem
            .fileExists(&pluginDir)
            .map_err(|error| error.to_string())?;
        if pluginEntry.exists {
            if !pluginEntry.isDirectory {
                return Err(format!("MCP plugin path is not a directory: {pluginDir}"));
            }
            self.filesystem
                .deleteFile(&pluginDir, true)
                .map_err(|error| format!("Failed to remove MCP plugin files: {error}"))?;
        }
        Ok(())
    }

    /// Imports MCP server entries from a JSON config payload and returns the inserted count.
    #[allow(non_snake_case)]
    pub fn mergeConfigFromJson(&self, jsonConfig: &str) -> Result<usize, String> {
        let parsedConfig = serde_json::from_str::<MCPConfig>(jsonConfig)
            .map_err(|error| format!("JSON format error: {error}"))?;
        if parsedConfig.mcpServers.is_empty() {
            return Err("No mcpServers field or mcpServers is empty".to_string());
        }
        let sanitized = self.sanitizeMCPConfig(parsedConfig, "mergeConfigFromJson");
        if sanitized.config.mcpServers.is_empty() {
            return Err("mcpServers is empty".to_string());
        }

        let mut current = self.readMCPConfig()?;
        let mut addedCount = 0usize;
        for (serverId, serverConfig) in sanitized.config.mcpServers {
            current.mcpServers.insert(serverId, serverConfig);
            addedCount += 1;
        }
        current = self.autoFillMissingMetadata(current);
        self.writeMCPConfig(&current)?;
        self.initializeMissingServerStatus()?;
        Ok(addedCount)
    }

    /// Returns the absolute path of the MCP configuration file.
    #[allow(non_snake_case)]
    pub fn getConfigFilePath(&self) -> String {
        storagePathString(&self.storePaths.mcp_config_path())
    }

    /// Returns the directory used for local MCP plugin runtime files.
    #[allow(non_snake_case)]
    pub fn getConfigDirectory(&self) -> String {
        storagePathString(&self.storePaths.mcp_plugins_dir())
    }

    /// Returns one MCP server config by id.
    #[allow(non_snake_case)]
    pub fn getMCPServer(&self, serverId: &str) -> Option<ServerConfig> {
        self.readMCPConfig().ok()?.mcpServers.get(serverId).cloned()
    }

    /// Reads definitions without treating corrupted data as a request to remove every server.
    #[allow(non_snake_case)]
    pub fn getAllMCPServersChecked(&self) -> Result<BTreeMap<String, ServerConfig>, String> {
        Ok(self.readMCPConfig()?.mcpServers)
    }

    /// Returns every configured MCP server keyed by server id.
    #[allow(non_snake_case)]
    pub fn getAllMCPServers(&self) -> BTreeMap<String, ServerConfig> {
        self.readMCPConfig()
            .map(|config| config.mcpServers)
            .unwrap_or_default()
    }

    /// Adds or replaces display metadata for an installed MCP plugin.
    #[allow(non_snake_case)]
    pub fn addOrUpdatePluginMetadata(
        &self,
        pluginId: &str,
        metadata: PluginMetadata,
    ) -> Result<(), String> {
        let mut config = self.readMCPConfig()?;
        config.pluginMetadata.insert(pluginId.to_string(), metadata);
        self.writeMCPConfig(&config)
    }

    /// Removes display metadata for an MCP plugin.
    #[allow(non_snake_case)]
    pub fn removePluginMetadata(&self, pluginId: &str) -> Result<(), String> {
        let mut config = self.readMCPConfig()?;
        config.pluginMetadata.remove(pluginId);
        self.writeMCPConfig(&config)
    }

    /// Returns display metadata for one MCP plugin.
    #[allow(non_snake_case)]
    pub fn getPluginMetadata(&self, pluginId: &str) -> Option<PluginMetadata> {
        self.readMCPConfig()
            .ok()?
            .pluginMetadata
            .get(pluginId)
            .cloned()
    }

    /// Returns all MCP plugin metadata keyed by plugin id.
    #[allow(non_snake_case)]
    pub fn getAllPluginMetadata(&self) -> BTreeMap<String, PluginMetadata> {
        self.readMCPConfig()
            .map(|config| config.pluginMetadata)
            .unwrap_or_default()
    }

    /// Updates runtime status, cached tool metadata, and timestamps for one MCP server.
    #[allow(non_snake_case)]
    pub fn updateServerStatus(
        &self,
        serverId: String,
        errorMessage: Option<String>,
        cachedTools: Option<Vec<CachedToolInfo>>,
        lastStartTime: Option<i64>,
        lastStopTime: Option<i64>,
    ) -> Result<(), String> {
        let mut statusMap = self.readServerStatus()?;
        let status = statusMap.entry(serverId.clone()).or_insert_with(|| ServerStatus {
            serverId,
            lastStartTime: 0,
            lastStopTime: 0,
            errorMessage: None,
            cachedTools: None,
            toolsCachedTime: 0,
        });
        status.apply_update(errorMessage, cachedTools, lastStartTime, lastStopTime);
        self.writeServerStatus(&statusMap)
    }

    /// Stores the latest discovered tools for an MCP server.
    #[allow(non_snake_case)]
    pub fn cacheServerTools(
        &self,
        serverId: String,
        tools: Vec<CachedToolInfo>,
    ) -> Result<(), String> {
        self.updateServerStatus(serverId, None, Some(tools), None, None)
    }

    /// Returns cached tool metadata for an MCP server.
    #[allow(non_snake_case)]
    pub fn getCachedTools(&self, serverId: &str) -> Option<Vec<CachedToolInfo>> {
        self.readServerStatus()
            .ok()?
            .get(serverId)
            .and_then(|status| status.cachedTools.clone())
    }

    /// Returns whether an MCP server has non-empty tool cache newer than one day.
    #[allow(non_snake_case)]
    pub fn hasValidToolCache(&self, serverId: &str) -> bool {
        let Some(status) = self
            .readServerStatus()
            .ok()
            .and_then(|map| map.get(serverId).cloned())
        else {
            return false;
        };
        let Some(tools) = status.cachedTools else {
            return false;
        };
        if tools.is_empty() || status.toolsCachedTime <= 0 {
            return false;
        }
        currentTimeMillis() - status.toolsCachedTime < 24 * 60 * 60 * 1000
    }

    /// Removes runtime status information for one MCP server.
    #[allow(non_snake_case)]
    pub fn removeServerStatus(&self, serverId: &str) -> Result<(), String> {
        let mut statusMap = self.readServerStatus()?;
        statusMap.remove(serverId);
        self.writeServerStatus(&statusMap)
    }

    /// Returns runtime status information for one MCP server.
    #[allow(non_snake_case)]
    pub fn getServerStatus(&self, serverId: &str) -> Option<ServerStatus> {
        self.readServerStatus().ok()?.get(serverId).cloned()
    }

    /// Returns runtime status information for every known MCP server.
    #[allow(non_snake_case)]
    pub fn getAllServerStatus(&self) -> BTreeMap<String, ServerStatus> {
        self.readServerStatus().unwrap_or_default()
    }

    /// Returns whether the last status timestamps indicate that the server is running.
    #[allow(non_snake_case)]
    pub fn isServerLikelyRunning(&self, serverId: &str) -> bool {
        let Some(status) = self.getServerStatus(serverId) else {
            return false;
        };
        status.lastStartTime > 0 && status.lastStartTime >= status.lastStopTime
    }

    /// Returns whether a configured MCP server is enabled.
    #[allow(non_snake_case)]
    pub fn isServerEnabled(&self, serverId: &str) -> bool {
        if let Some(serverConfig) = self.getMCPServer(serverId) {
            return !serverConfig.disabled;
        }
        true
    }

    /// Enables or disables a configured MCP server.
    #[allow(non_snake_case)]
    pub fn setServerEnabled(&self, serverId: &str, enabled: bool) -> Result<(), String> {
        let mut config = self.readMCPConfig()?;
        if let Some(serverConfig) = config.mcpServers.get_mut(serverId) {
            serverConfig.disabled = !enabled;
            return self.writeMCPConfig(&config);
        }
        Err(format!(
            "Cannot set enabled state, server config not found: {serverId}"
        ))
    }

    /// Returns the runtime directory used by an installed MCP plugin.
    #[allow(non_snake_case)]
    pub fn getPluginRuntimeDirectory(&self, pluginId: &str) -> String {
        self.storePaths
            .mcp_plugins_dir()
            .join(pluginId.split('/').last().unwrap_or(pluginId))
            .to_string_lossy().replace('\\', "/")
    }

    /// Creates the validated working directory through the file-system host before launch.
    #[allow(non_snake_case)]
    pub fn preparePluginRuntimeDirectory(&self, pluginId: &str) -> Result<String, String> {
        let directory = self.pluginDirectoryPath(pluginId)?;
        self.filesystem
            .makeDirectory(&directory, true)
            .map_err(|error| format!("Failed to prepare MCP working directory: {error}"))?;
        Ok(directory)
    }

    /// Exports one plugin server config as a pretty JSON document.
    #[allow(non_snake_case)]
    pub fn getPluginConfig(&self, pluginId: &str) -> String {
        if let Some(serverConfig) = self.getMCPServer(pluginId) {
            let mut config = MCPConfig::default();
            config.mcpServers.insert(pluginId.to_string(), serverConfig);
            return serde_json::to_string_pretty(&config).unwrap_or_else(|_| "{}".to_string());
        }
        serde_json::to_string_pretty(&MCPConfig::default()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Saves one plugin server config from either a full MCP config JSON or a server JSON.
    #[allow(non_snake_case)]
    pub fn savePluginConfig(&self, pluginId: &str, configJson: &str) -> Result<bool, String> {
        let parsedServerConfig = serde_json::from_str::<MCPConfig>(configJson)
            .ok()
            .and_then(|config| config.mcpServers.get(pluginId).cloned())
            .or_else(|| serde_json::from_str::<ServerConfig>(configJson).ok());
        let Some(serverConfig) = parsedServerConfig else {
            return Ok(false);
        };
        let Some(sanitizedServer) =
            self.sanitizeServerConfig(pluginId, serverConfig, "savePluginConfig")
        else {
            return Ok(false);
        };
        let mut config = self.readMCPConfig()?;
        config
            .mcpServers
            .insert(pluginId.to_string(), sanitizedServer);
        self.writeMCPConfig(&config)?;
        Ok(true)
    }

    /// Exports MCP config and server status as one JSON document.
    #[allow(non_snake_case)]
    pub fn exportConfigAsJson(&self) -> String {
        serde_json::json!({
            "mcpConfig": self.readMCPConfig().unwrap_or_default(),
            "serverStatus": self.readServerStatus().unwrap_or_default(),
            "exportTime": currentTimeMillis(),
            "version": "1.0"
        })
        .to_string()
    }

    /// Imports MCP config and server status from an exported JSON document.
    #[allow(non_snake_case)]
    pub fn importConfigFromJson(&self, json: &str) -> Result<bool, String> {
        let value =
            serde_json::from_str::<serde_json::Value>(json).map_err(|error| error.to_string())?;
        if let Some(configValue) = value.get("mcpConfig") {
            let rawConfig = serde_json::from_value::<MCPConfig>(configValue.clone())
                .map_err(|error| error.to_string())?;
            let sanitized = self.sanitizeMCPConfig(rawConfig, "importConfigFromJson");
            self.writeMCPConfig(&self.autoFillMissingMetadata(sanitized.config))?;
        }
        if let Some(statusValue) = value.get("serverStatus") {
            let status =
                serde_json::from_value::<BTreeMap<String, ServerStatus>>(statusValue.clone())
                    .map_err(|error| error.to_string())?;
            self.writeServerStatus(&status)?;
        }
        Ok(true)
    }

    #[allow(non_snake_case)]
    fn initializeMissingServerStatus(&self) -> Result<(), String> {
        let config = self.readMCPConfig()?;
        let mut status = self.readServerStatus()?;
        let mut changed = false;
        for serverId in config.mcpServers.keys() {
            if !status.contains_key(serverId) {
                status.insert(
                    serverId.clone(),
                    ServerStatus {
                        serverId: serverId.clone(),
                        lastStartTime: 0,
                        lastStopTime: 0,
                        errorMessage: None,
                        cachedTools: None,
                        toolsCachedTime: 0,
                    },
                );
                changed = true;
            }
        }
        if changed {
            self.writeServerStatus(&status)?;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    fn sanitizeServerConfig(
        &self,
        _serverId: &str,
        serverConfig: ServerConfig,
        _source: &str,
    ) -> Option<ServerConfig> {
        let command = serverConfig.command.trim().to_string();
        let url = serverConfig
            .url
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let transportType = serverConfig
            .r#type
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if command.is_empty() && url.is_none() {
            return None;
        }
        Some(ServerConfig {
            command,
            args: serverConfig
                .args
                .into_iter()
                .filter(|item| !item.trim().is_empty())
                .collect(),
            url,
            r#type: transportType,
            headers: cleanEnv(serverConfig.headers),
            bearerToken: serverConfig.bearerToken,
            disabled: serverConfig.disabled,
            autoApprove: serverConfig
                .autoApprove
                .into_iter()
                .filter(|item| !item.trim().is_empty())
                .collect(),
            env: cleanEnv(serverConfig.env),
        })
    }

    #[allow(non_snake_case)]
    fn sanitizeMCPConfig(&self, config: MCPConfig, source: &str) -> SanitizedConfigResult {
        let mut sanitizedServers = BTreeMap::new();
        let mut removedServerIds = Vec::new();
        for (serverId, serverConfig) in config.mcpServers {
            if let Some(sanitizedServer) =
                self.sanitizeServerConfig(&serverId, serverConfig, source)
            {
                sanitizedServers.insert(serverId, sanitizedServer);
            } else {
                removedServerIds.push(serverId);
            }
        }

        let mut sanitizedMetadata = config.pluginMetadata;
        let mut removedMetadataIds = Vec::new();
        for serverId in &removedServerIds {
            sanitizedMetadata.remove(serverId);
            removedMetadataIds.push(serverId.clone());
        }

        SanitizedConfigResult {
            config: MCPConfig {
                mcpServers: sanitizedServers,
                pluginMetadata: sanitizedMetadata,
            },
            removedServerIds,
            removedMetadataIds,
        }
    }

    #[allow(non_snake_case)]
    fn autoFillMissingMetadata(&self, config: MCPConfig) -> MCPConfig {
        let mut metadata = config.pluginMetadata.clone();
        for serverId in config.mcpServers.keys() {
            if metadata.contains_key(serverId) {
                continue;
            }
            metadata.insert(
                serverId.clone(),
                PluginMetadata {
                    name: displayNameFromId(serverId),
                    description: String::new(),
                    author: "Unknown".to_string(),
                    version: "1.0.0".to_string(),
                },
            );
        }
        MCPConfig {
            mcpServers: config.mcpServers,
            pluginMetadata: metadata,
        }
    }

    /// Reads each MCP definition from its independent installation owner.
    #[allow(non_snake_case)]
    fn readMCPConfig(&self) -> Result<MCPConfig, String> {
        let mut config = MCPConfig::default();
        for record in ExtensionStore::default().activeRecords("mcp")? {
            let mut server: ServerConfig = serde_json::from_value(record.settings["server"].clone())
                .map_err(|e| e.to_string())?;
            server.normalize_remote_transport();
            config.mcpServers.insert(record.id.clone(), server);
            let metadata = serde_json::from_value(record.settings["metadata"].clone())
                .map_err(|e| e.to_string())?;
            config.pluginMetadata.insert(record.id, metadata);
        }
        Ok(config)
    }

    /// Writes MCP config per owner and never synchronizes a local executable deployment.
    #[allow(non_snake_case)]
    fn writeMCPConfig(&self, config: &MCPConfig) -> Result<(), String> {
        let mut config = self.autoFillMissingMetadata(config.clone());
        for server in config.mcpServers.values_mut() {
            server.normalize_remote_transport();
        }
        let store = ExtensionStore::default();
        let records = store.activeRecords("mcp")?;
        for record in &records {
            if let Some(server) = config.mcpServers.get(&record.id) {
                if record.scope == "space"
                    && (server.url.as_ref().is_none_or(|url| url.trim().is_empty())
                        || !server.command.trim().is_empty())
                {
                    return Err(format!(
                        "Local MCP can only belong to this device: {}",
                        record.id
                    ));
                }
            }
        }
        for (id, server) in &config.mcpServers {
            let metadata = config
                .pluginMetadata
                .get(id)
                .ok_or("MCP metadata is missing")?;
            let settings = serde_json::json!({"server": server, "metadata": metadata});
            if records.iter().any(|record| record.id == *id) {
                store.setSettings("mcp", id, settings)?;
            } else {
                store.registerDevice("mcp", id, "", settings)?;
            }
        }
        for record in &records {
            if !config.mcpServers.contains_key(&record.id) {
                store.delete("mcp", &record.id)?;
            }
        }
        Ok(())
    }

    /// Validates all imported entries before adding new servers to the selected installation location.
    #[allow(non_snake_case)]
    pub fn mergeConfigFromJsonWithScope(
        &self,
        jsonConfig: &str,
        scope: &str,
    ) -> Result<usize, String> {
        ExtensionStore::root("mcp", scope)?;
        let config: MCPConfig = serde_json::from_str(jsonConfig).map_err(|e| e.to_string())?;
        if config.mcpServers.is_empty() {
            return Err("MCP configuration has no servers".to_string());
        }
        let current = self.readMCPConfig()?;
        for (id, server) in &config.mcpServers {
            if current.mcpServers.contains_key(id) {
                return Err(format!("MCP already exists: {id}"));
            }
            let command = !server.command.trim().is_empty();
            let remote = server
                .url
                .as_ref()
                .is_some_and(|url| !url.trim().is_empty());
            if command == remote {
                return Err(format!(
                    "MCP must declare exactly one deployment type: {id}"
                ));
            }
            if scope == "space" && command {
                return Err(format!("Local MCP can only belong to this device: {id}"));
            }
        }
        let config = self.autoFillMissingMetadata(config);
        let count = config.mcpServers.len();
        let mut merged = current;
        merged.mcpServers.extend(config.mcpServers.clone());
        merged.pluginMetadata.extend(config.pluginMetadata);
        self.writeMCPConfig(&merged)?;
        for id in config.mcpServers.keys() {
            if scope == "space" {
                ExtensionStore::default().moveScope("mcp", id, scope)?;
            }
        }
        self.initializeMissingServerStatus()?;
        Ok(count)
    }

    #[allow(non_snake_case)]
    fn readServerStatus(&self) -> Result<BTreeMap<String, ServerStatus>, String> {
        let path = storagePathString(&self.storePaths.mcp_server_status_path());
        if !self
            .filesystem
            .fileExists(&path)
            .map_err(|error| error.to_string())?
            .exists
        {
            return Ok(BTreeMap::new());
        }
        let text = self
            .filesystem
            .readFile(&path)
            .map_err(|error| error.to_string())?;
        serde_json::from_str::<BTreeMap<String, ServerStatus>>(&text)
            .map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    fn writeServerStatus(&self, status: &BTreeMap<String, ServerStatus>) -> Result<(), String> {
        self.ensureMcpPluginsDirectory()?;
        let text = serde_json::to_string_pretty(status).map_err(|error| error.to_string())?;
        self.filesystem
            .writeFile(
                &storagePathString(&self.storePaths.mcp_server_status_path()),
                &text,
                false,
            )
            .map_err(|error| error.to_string())
    }

    /// Creates the host-owned MCP plugin storage directory.
    #[allow(non_snake_case)]
    fn ensureMcpPluginsDirectory(&self) -> Result<(), String> {
        self.filesystem
            .makeDirectory(&self.getConfigDirectory(), true)
            .map_err(|error| error.to_string())
    }

    /// Resolves a validated MCP server id to a child directory below the MCP plugin root.
    fn pluginDirectoryPath(&self, serverId: &str) -> Result<String, String> {
        let directoryName = serverId
            .rsplit(['/', '\\'])
            .next()
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != "." && *name != "..")
            .ok_or_else(|| format!("MCP plugin directory name is invalid: {serverId}"))?;
        if directoryName.contains(['/', '\\']) {
            return Err(format!("MCP plugin directory name is invalid: {serverId}"));
        }
        Ok(format!(
            "{}/{}",
            self.getConfigDirectory().trim_end_matches(['/', '\\']),
            directoryName
        ))
    }
}

/// Converts a mapped runtime path to the file-host path representation.
fn storagePathString(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[allow(non_snake_case)]
fn cleanEnv(env: BTreeMap<String, String>) -> BTreeMap<String, String> {
    env.into_iter()
        .filter(|(key, _)| !key.trim().is_empty())
        .collect()
}

#[allow(non_snake_case)]
fn displayNameFromId(serverId: &str) -> String {
    serverId
        .replace(['_', '-'], " ")
        .split_whitespace()
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(non_snake_case)]
fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

#[allow(non_snake_case)]
fn unknownAuthor() -> String {
    "Unknown".to_string()
}

#[allow(non_snake_case)]
fn emptyJsonObjectString() -> String {
    "{}".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remote_config_normalizes_only_known_transport_aliases() {
        for (input, expected) in [
            (json!(" Streamable_HTTP "), json!("streamable-http")),
            (json!("streamable-http"), json!("streamable-http")),
            (json!("httpStream"), json!("streamable-http")),
            (json!("SSE"), json!("sse")),
            (json!("http"), json!("http")),
            (serde_json::Value::Null, serde_json::Value::Null),
        ] {
            let mut server: ServerConfig = serde_json::from_value(json!({
                "url": "https://test.invalid/mcp",
                "type": input,
                "disabled": true,
                "autoApprove": [],
                "bearerToken": "fixture-token",
            })).unwrap();
            server.normalize_remote_transport();
            let saved = serde_json::to_value(&server).unwrap();
            assert_eq!(saved["type"], expected);
            assert_eq!(saved["url"], "https://test.invalid/mcp");
            assert_eq!(saved["disabled"], true);
            assert_eq!(saved["autoApprove"], json!([]));
            assert_eq!(saved["bearerToken"], "fixture-token");
        }
        let mut local: ServerConfig = serde_json::from_value(json!({
            "command": "fixture", "type": "streamable_http"
        })).unwrap();
        local.normalize_remote_transport();
        assert_eq!(local.r#type.as_deref(), Some("streamable_http"));
    }

    #[test]
    fn startup_status_preserves_last_success_on_failure_and_clears_error_on_recovery() {
        let mut status = ServerStatus {
            serverId: "fixture".into(),
            lastStartTime: 0,
            lastStopTime: 0,
            errorMessage: None,
            cachedTools: None,
            toolsCachedTime: 0,
        };
        status.apply_update(Some("unsupported transport".into()), None, None, None);
        assert_eq!(status.lastStartTime, 0);
        assert_eq!(status.errorMessage.as_deref(), Some("unsupported transport"));
        assert!(status.cachedTools.is_none());

        status.apply_update(None, Some(vec![CachedToolInfo::default()]), Some(10), None);
        assert_eq!(status.lastStartTime, 10);
        assert!(status.errorMessage.is_none());
        let cache_time = status.toolsCachedTime;
        status.apply_update(None, None, None, Some(11));
        status.apply_update(Some("connection failed".into()), None, None, None);
        assert_eq!(status.lastStartTime, 10);
        assert_eq!(status.lastStopTime, 11);
        assert_eq!(status.toolsCachedTime, cache_time);
        assert_eq!(status.cachedTools.as_ref().unwrap().len(), 1);
        assert_eq!(status.errorMessage.as_deref(), Some("connection failed"));

        status.apply_update(None, Some(vec![]), Some(12), None);
        assert_eq!(status.lastStartTime, 12);
        assert_eq!(status.lastStopTime, 11);
        assert!(status.errorMessage.is_none());
        assert_eq!(status.cachedTools, Some(vec![]));
    }
}
