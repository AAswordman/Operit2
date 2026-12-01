use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient;
use operit_host_api::HostManager::HostManager;
use operit_tools::tools::mcp::MCPServerConfig::MCPServerConfig;

#[derive(Clone)]
pub struct MCPManager {
    inner: Arc<Mutex<MCPManagerState>>,
}

struct MCPManagerState {
    context: HostManager,
    clientCache: BTreeMap<String, MCPBridgeClient>,
    serverConfigCache: BTreeMap<String, MCPServerConfig>,
    connectionFailureReasons: BTreeMap<String, String>,
}

type RuntimeManagers = Vec<(Weak<dyn operit_host_api::RuntimeStorageHost>, Arc<Mutex<MCPManagerState>>)>;
static INSTANCES: OnceLock<Mutex<RuntimeManagers>> = OnceLock::new();

impl MCPManager {
    /// Shares MCP state only between callers belonging to the same runtime storage owner.
    #[allow(non_snake_case)]
    pub fn getInstance(context: HostManager) -> Self {
        let owner = Arc::downgrade(context.runtimeStorageHost.as_ref().expect("MCP requires runtime storage"));
        let mut managers = INSTANCES.get_or_init(|| Mutex::new(Vec::new())).lock().expect("MCP registry mutex poisoned");
        if let Some((_, inner)) = managers.iter().find(|(key, _)| Weak::ptr_eq(key, &owner)) {
            return Self { inner: inner.clone() };
        }
        let inner = Arc::new(Mutex::new(MCPManagerState {
            context,
            clientCache: BTreeMap::new(),
            serverConfigCache: BTreeMap::new(),
            connectionFailureReasons: BTreeMap::new(),
        }));
        managers.push((owner, inner.clone()));
        Self { inner }
    }

    /// Returns whether a server name has been registered.
    #[allow(non_snake_case)]
    pub fn isServerRegistered(&self, serverName: &str) -> bool {
        self.inner
            .lock()
            .expect("mcp manager mutex poisoned")
            .serverConfigCache
            .contains_key(serverName)
    }

    /// Returns all registered MCP server configurations.
    #[allow(non_snake_case)]
    pub fn getRegisteredServers(&self) -> BTreeMap<String, MCPServerConfig> {
        self.inner
            .lock()
            .expect("mcp manager mutex poisoned")
            .serverConfigCache
            .clone()
    }

    /// Returns the most recent connection failure detail for a server.
    #[allow(non_snake_case)]
    pub fn getLastConnectionFailureReason(&self, serverName: &str) -> Option<String> {
        self.inner
            .lock()
            .expect("mcp manager mutex poisoned")
            .connectionFailureReasons
            .get(serverName)
            .cloned()
    }

    /// Returns a metadata client without starting network I/O or waiting under a lock.
    pub fn getClientForMetadata(&self, serverName: &str) -> Option<MCPBridgeClient> {
        let guard = self.inner.lock().expect("mcp manager mutex poisoned");
        if !guard.serverConfigCache.contains_key(serverName) { return None; }
        Some(guard.clientCache.get(serverName).cloned()
            .unwrap_or_else(|| MCPBridgeClient::new(guard.context.clone(), serverName.to_string())))
    }

    /// Returns a connected bridge client for a registered MCP server.
    #[allow(non_snake_case)]
    pub async fn getOrCreateClient(&self, serverName: &str) -> Option<MCPBridgeClient> {
        let client = self.getClientForMetadata(serverName)?;
        if client.connect().await {
            let mut guard = self.inner.lock().expect("mcp manager mutex poisoned");
            guard.clientCache.insert(serverName.into(), client.clone());
            guard.connectionFailureReasons.remove(serverName);
            return Some(client);
        }
        let mut guard = self.inner.lock().expect("mcp manager mutex poisoned");
        guard.clientCache.remove(serverName);
        guard.connectionFailureReasons.insert(serverName.into(), client.getLastConnectionFailureDetail()
            .unwrap_or_else(|| "MCP connection failed without diagnostics".into()));
        None
    }

    /// Registers or replaces an MCP server configuration.
    #[allow(non_snake_case)]
    pub fn registerServer(&self, serverName: String, serverConfig: MCPServerConfig) {
        let mut guard = self.inner.lock().expect("mcp manager mutex poisoned");
        guard
            .serverConfigCache
            .insert(serverName.clone(), serverConfig);
        guard.connectionFailureReasons.remove(&serverName);
        guard.clientCache.remove(&serverName);
    }

    /// Registers an MCP server from an endpoint URL and description.
    #[allow(non_snake_case)]
    pub fn registerServerFromEndpoint(
        &self,
        serverName: String,
        endpoint: String,
        description: String,
    ) {
        self.registerServer(
            serverName.clone(),
            MCPServerConfig {
                name: serverName,
                endpoint,
                description,
                capabilities: vec!["tools".to_string()],
                extraData: BTreeMap::new(),
            },
        );
    }

    /// Removes an MCP server and disconnects its cached client.
    #[allow(non_snake_case)]
    pub fn unregisterServer(&self, serverName: &str) {
        let mut guard = self.inner.lock().expect("mcp manager mutex poisoned");
        guard.serverConfigCache.remove(serverName);
        guard.connectionFailureReasons.remove(serverName);
        if let Some(client) = guard.clientCache.remove(serverName) {
            client.disconnect();
        }
    }

    /// Disconnects all cached MCP bridge clients.
    #[allow(non_snake_case)]
    pub fn shutdown(&self) {
        let mut guard = self.inner.lock().expect("mcp manager mutex poisoned");
        for (_, client) in std::mem::take(&mut guard.clientCache) {
            client.disconnect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps identical server names and cached connections isolated across runtime owners.
    #[test]
    fn managers_share_only_with_their_storage_owner() {
        let root = std::env::temp_dir().join(format!("operit-mcp-owners-{}", uuid::Uuid::new_v4()));
        let firstHost = HostManager::new().withRuntimeStorageHost(Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("first"), root.join("first-workspaces")),
        ));
        let secondHost = HostManager::new().withRuntimeStorageHost(Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("second"), root.join("second-workspaces")),
        ));
        let first = MCPManager::getInstance(firstHost.clone());
        first.registerServerFromEndpoint("same-name".into(), "https://first.test".into(), "first".into());
        let second = MCPManager::getInstance(secondHost);
        assert!(!second.isServerRegistered("same-name"));
        second.registerServerFromEndpoint("same-name".into(), "https://second.test".into(), "second".into());
        assert_eq!(first.getRegisteredServers()["same-name"].endpoint, "https://first.test");
        assert_eq!(second.getRegisteredServers()["same-name"].endpoint, "https://second.test");
        assert!(Arc::ptr_eq(&first.inner, &MCPManager::getInstance(firstHost).inner));
    }
}
