use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use arc_swap::{ArcSwap, ArcSwapOption};

use crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient;
use operit_host_api::HostManager::HostManager;
use operit_tools::tools::mcp::MCPServerConfig::MCPServerConfig;

#[derive(Clone)]
pub struct MCPManager {
    inner: Arc<ArcSwap<MCPManagerState>>,
}

#[derive(Clone)]
struct MCPManagerState {
    context: HostManager,
    clientCache: BTreeMap<String, MCPBridgeClient>,
    serverConfigCache: BTreeMap<String, MCPServerConfig>,
    hiddenServers: BTreeSet<String>,
    connectionFailureReasons: BTreeMap<String, String>,
}

type RuntimeManagers = Vec<(Weak<dyn operit_host_api::RuntimeStorageHost>, Arc<ArcSwap<MCPManagerState>>)>;
static INSTANCES: ArcSwapOption<RuntimeManagers> = ArcSwapOption::const_empty();

impl MCPManager {
    /// Locates the runtime that owns this storage without initializing another manager.
    fn find(managers: &RuntimeManagers, owner: &Weak<dyn operit_host_api::RuntimeStorageHost>) -> Option<Self> {
        managers.iter().find(|(key, _)| Weak::ptr_eq(key, owner))
            .map(|(_, inner)| Self { inner: inner.clone() })
    }

    /// Shares MCP state only between callers belonging to the same runtime storage owner.
    #[allow(non_snake_case)]
    pub fn getInstance(context: HostManager) -> Self {
        let owner = Arc::downgrade(context.runtimeStorageHost.as_ref().expect("MCP requires runtime storage"));
        let find = |managers: &RuntimeManagers| Self::find(managers, &owner);
        if let Some(manager) = INSTANCES.load().as_deref().and_then(&find) {
            return manager;
        }
        let inner = Arc::new(ArcSwap::from_pointee(MCPManagerState {
            context,
            clientCache: BTreeMap::new(),
            serverConfigCache: BTreeMap::new(),
            hiddenServers: BTreeSet::new(),
            connectionFailureReasons: BTreeMap::new(),
        }));
        let previous = INSTANCES.rcu(|current| {
            if current.as_deref().and_then(&find).is_some() { return current.clone(); }
            let mut managers = current.as_deref().cloned().unwrap_or_default();
            managers.push((owner.clone(), inner.clone()));
            Some(Arc::new(managers))
        });
        previous.as_deref().and_then(find).unwrap_or(Self { inner })
    }

    /// Returns whether a server name has been registered.
    #[allow(non_snake_case)]
    pub fn isServerRegistered(&self, serverName: &str) -> bool {
        self.inner
            .load()
            .serverConfigCache
            .contains_key(serverName)
    }

    /// Returns only registrations whose persisted definitions are still enabled.
    pub(crate) fn catalogServerNames(&self) -> Vec<String> {
        let state = self.inner.load();
        state.serverConfigCache.keys().filter(|name| !state.hiddenServers.contains(*name)).cloned().collect()
    }

    /// Publishes local configuration changes to the owning registry without restarting clients.
    pub(crate) fn publishServerVisibility(
        storage: &Arc<dyn operit_host_api::RuntimeStorageHost>,
        servers: &BTreeMap<String, crate::tools::mcp_runtime::MCPLocalServer::ServerConfig>,
    ) {
        let owner = Arc::downgrade(storage);
        let Some(manager) = INSTANCES.load().as_deref().and_then(|entries| Self::find(entries, &owner)) else {
            return;
        };
        manager.update(|state| {
            state.hiddenServers = state.serverConfigCache.keys()
                .filter(|name| servers.get(*name).is_none_or(|server| server.disabled))
                .cloned().collect();
        });
    }

    /// Returns all registered MCP server configurations.
    #[allow(non_snake_case)]
    pub fn getRegisteredServers(&self) -> BTreeMap<String, MCPServerConfig> {
        self.inner
            .load()
            .serverConfigCache
            .clone()
    }

    /// Returns the most recent connection failure detail for a server.
    #[allow(non_snake_case)]
    pub fn getLastConnectionFailureReason(&self, serverName: &str) -> Option<String> {
        self.inner
            .load()
            .connectionFailureReasons
            .get(serverName)
            .cloned()
    }

    /// Returns a metadata client without starting network I/O or waiting under a lock.
    pub fn getClientForMetadata(&self, serverName: &str) -> Option<MCPBridgeClient> {
        let guard = self.inner.load();
        if !guard.serverConfigCache.contains_key(serverName) { return None; }
        Some(guard.clientCache.get(serverName).cloned()
            .unwrap_or_else(|| MCPBridgeClient::new(guard.context.clone(), serverName.to_string())))
    }

    /// Returns a connected bridge client for a registered MCP server.
    #[allow(non_snake_case)]
    pub async fn getOrCreateClient(&self, serverName: &str) -> Option<MCPBridgeClient> {
        let client = self.getClientForMetadata(serverName)?;
        let connected = client.connect().await;
        let failure = (!connected).then(|| client.getLastConnectionFailureDetail()
            .unwrap_or_else(|| "MCP connection failed without diagnostics".into()));
        self.update(|state| {
            if let Some(failure) = &failure {
                state.clientCache.remove(serverName);
                state.connectionFailureReasons.insert(serverName.into(), failure.clone());
            } else {
                state.clientCache.insert(serverName.into(), client.clone());
                state.connectionFailureReasons.remove(serverName);
            }
        });
        connected.then_some(client)
    }

    /// Registers or replaces an MCP server configuration.
    #[allow(non_snake_case)]
    pub fn registerServer(&self, serverName: String, serverConfig: MCPServerConfig) {
        self.update(|state| {
            state.serverConfigCache.insert(serverName.clone(), serverConfig.clone());
            state.hiddenServers.remove(&serverName);
            state.connectionFailureReasons.remove(&serverName);
            state.clientCache.remove(&serverName);
        });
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
        let previous = self.update(|state| {
            state.serverConfigCache.remove(serverName);
            state.hiddenServers.remove(serverName);
            state.connectionFailureReasons.remove(serverName);
            state.clientCache.remove(serverName);
        });
        if let Some(client) = previous.clientCache.get(serverName) {
            client.disconnect();
        }
    }

    /// Disconnects all cached MCP bridge clients.
    #[allow(non_snake_case)]
    pub fn shutdown(&self) {
        let previous = self.update(|state| state.clientCache.clear());
        for client in previous.clientCache.values() {
            client.disconnect();
        }
    }

    /// Publishes an updated manager snapshot and returns the state it replaced.
    fn update(&self, mut edit: impl FnMut(&mut MCPManagerState)) -> Arc<MCPManagerState> {
        self.inner.rcu(|current| {
            let mut state = (**current).clone();
            edit(&mut state);
            state
        })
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
