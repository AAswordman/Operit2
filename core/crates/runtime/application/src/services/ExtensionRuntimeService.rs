//! Extension activation is a consumer of committed data, not part of sync dispatch.
use operit_host_api::HostManager::HostManager;
use operit_store::SyncAppliedChanges::{self, SyncAppliedSubscription};
use operit_store::SyncOperationStore::SyncOperation;
use operit_tools::tools::mcp::MCPManager::MCPManager;
use operit_tools::tools::mcp_runtime::plugins::{MCPBridge::MCPBridge, MCPStarter::MCPStarter};
use operit_tools::tools::mcp_runtime::MCPLocalServer::MCPLocalServer;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_util::AppLogger::AppLogger;
use std::sync::Arc;
use arc_swap::ArcSwap;

#[derive(Clone, Copy, Default)]
struct Changes {
    packages: bool,
    mcp: bool,
    a2a: bool,
    catalog: bool,
}
impl Changes {
    /// Coalesces committed installation changes for one activation pass.
    fn merge(&mut self, other: Self) {
        self.packages |= other.packages;
        self.mcp |= other.mcp;
        self.a2a |= other.a2a;
        self.catalog |= other.catalog;
    }
}
#[derive(Clone, Copy, Default)]
struct Pending {
    changes: Changes,
    scheduled: bool,
}
struct Worker {
    host: HostManager,
    tools: AIToolHandler,
    pending: ArcSwap<Pending>,
}

/// The owning application keeps this subscription alive and drops it on shutdown.
pub fn start(host: HostManager, tools: AIToolHandler) -> Option<SyncAppliedSubscription> {
    let storage = host.runtimeStorageHost.clone()?;
    let worker = Arc::new(Worker {
        host,
        tools,
        pending: ArcSwap::from_pointee(Pending::default()),
    });
    Some(SyncAppliedChanges::subscribe(storage, move |operations| {
        let changes = classify(operations);
        if !changes.catalog {
            return;
        }
        let previous = worker.pending.rcu(|current| {
            let mut pending = **current;
            pending.changes.merge(changes);
            pending.scheduled = true;
            pending
        });
        if previous.scheduled {
            return;
        }
        let task = worker.clone();
        let result = worker
            .host
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or_else(|| "Runtime scheduler is required for extension activation".to_string())
            .and_then(|scheduler| {
                scheduler
                    .scheduleHostRuntimeAsyncTask(
                        "operit-extension-refresh",
                        Box::new(move || Box::pin(async move { task.run().await })),
                    )
                    .map_err(|e| e.to_string())
            });
        if let Err(error) = result {
            worker.pending.rcu(|current| Pending { scheduled: false, ..**current });
            AppLogger::e("ExtensionRuntimeService", &error);
        }
    }))
}

/// Activates installations only from their canonical synchronized files.
fn classify(operations: &[SyncOperation]) -> Changes {
    let mut changes = Changes::default();
    for operation in operations {
        if operation.domain != "runtime_file" {
            continue;
        }
        let path = &operation.entityId;
        let Some(relative) = path.strip_prefix("runtime/extensions/space/") else {
            continue;
        };
        changes.catalog = true;
        changes.packages |=
            relative.starts_with("packages/") || relative.starts_with("records/package-");
        changes.mcp |= relative.starts_with("records/mcp-");
        changes.a2a |= relative.starts_with("records/a2a-");
    }
    changes
}

impl Worker {
    /// Consumes committed changes independently from synchronization transactions.
    async fn run(&self) {
        // Retry activation independently of already committed data. Failed work remains pending
        // for the next notification; normal startup also reconstructs runtime state from storage.
        let mut failures = 0;
        loop {
            let previous = self.pending.rcu(|current| Pending {
                changes: Changes::default(),
                scheduled: current.changes.catalog,
            });
            let changes = previous.changes;
            if !changes.catalog {
                return;
            }
            match self.refresh(changes).await {
                Ok(()) => failures = 0,
                Err(error) => {
                    AppLogger::e(
                        "ExtensionRuntimeService",
                        &format!("Activation failed; sync data retained: {error}"),
                    );
                    failures += 1;
                    self.pending.rcu(|current| {
                        let mut pending = **current;
                        pending.changes.merge(changes);
                        pending.scheduled = failures < 3;
                        pending
                    });
                    if failures >= 3 {
                        return;
                    }
                }
            }
        }
    }

    /// Reloads canonical installations while preserving unchanged execution engines.
    async fn refresh(&self, changes: Changes) -> Result<(), String> {
        if changes.packages {
            let storage = self
                .host
                .runtimeStorageHost
                .clone()
                .ok_or("Runtime storage is missing")?;
            // Compatibility upgrades must finish before scanning the installation directory.
            operit_store::ExtensionStore::ExtensionStore::new(storage).records("package")?;
            let manager = self.tools.getOrCreatePackageManager();
            operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::reloadRegistry(manager).await?;
        }
        if changes.a2a && !changes.packages {
            operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&self.tools.getOrCreatePackageManager(), |owner| owner.reloadA2APackages()).await;
        }
        if changes.mcp {
            // Propagate malformed/conflicting definitions BEFORE making destructive changes.
            let local = MCPLocalServer::getInstance(&self.host);
            let definitions = local.getAllMCPServersChecked()?;
            let manager = MCPManager::getInstance(self.host.clone());
            let bridge = MCPBridge::getInstance(&self.host);
            for id in manager.getRegisteredServers().keys() {
                if definitions.get(id).is_none_or(|server| server.disabled) {
                    manager.unregisterServer(id);
                    bridge.unregisterMcpService(id);
                }
            }
            let storage = self
                .host
                .runtimeStorageHost
                .clone()
                .ok_or("Runtime storage is missing")?;
            let records =
                operit_store::ExtensionStore::ExtensionStore::new(storage).records("mcp")?;
            let starter = MCPStarter::new(self.host.clone());
            for record in records.into_iter().filter(|record| record.scope == "space") {
                if definitions
                    .get(&record.id)
                    .is_some_and(|server| !server.disabled)
                    && !starter.startPlugin(&record.id, |_| {}).await
                {
                    return Err(format!("Unable to activate shared MCP: {}", record.id));
                }
            }
        }
        operit_store::ExtensionStore::notifyCatalogChanged();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_store::SyncOperationStore::SyncOperationSemantics;
    use serde_json::{json, Value};

    fn operation(domain: &str, path: &str) -> SyncOperation {
        let (entityId, payload) = if domain == "preferences" {
            (
                serde_json::to_string(&(path, "settings")).unwrap(),
                json!({
                    "storagePath": path, "key": "settings", "value": "{}", "encrypted": false
                }),
            )
        } else {
            (path.to_string(), Value::Null)
        };
        SyncOperation {
            opId: "test:1".into(),
            originDeviceId: "test".into(),
            sequence: 1,
            domain: domain.into(),
            entityType: "file".into(),
            entityId,
            operation: if domain == "preferences" {
                "set"
            } else {
                "upsert"
            }
            .into(),
            semantics: SyncOperationSemantics::EntityState,
            payload,
            createdAt: 0,
            schemaVersion: 1,
        }
    }

    #[test]
    fn config_and_skill_changes_do_not_reload_plugins_or_restart_mcp() {
        for path in [
            "plugins/configs/demo/env.json",
            "skills/demo/SKILL.md",
            "records/skill-demo.json",
        ] {
            let changes = classify(&[operation(
                "runtime_file",
                &format!("runtime/extensions/space/{path}"),
            )]);
            assert!(changes.catalog);
            assert!(!changes.packages && !changes.mcp);
        }
    }

    /// Retired preference operations cannot independently change installed packages.
    #[test]
    fn retired_settings_do_not_activate_installations() {
        let changes = classify(&[operation("preferences", "runtime/extensions/space/settings/package-demo.preferences.json")]);
        assert!(!changes.catalog);
        let changes = classify(&[operation("runtime_file", "runtime/extensions/space/records/package-demo.json")]);
        assert!(changes.catalog && changes.packages);
    }

    #[test]
    fn a2a_changes_refresh_package_projection_without_reloading_plugins_or_mcp() {
        let changes = classify(&[operation("runtime_file", "runtime/extensions/space/records/a2a-demo.json")]);
        assert!(changes.catalog && changes.a2a);
        assert!(!changes.packages && !changes.mcp);
    }

    #[test]
    fn mcp_changes_do_not_reload_packages_and_unrelated_files_are_ignored() {
        let changes = classify(&[operation(
            "runtime_file",
            "runtime/extensions/space/records/mcp-demo.json",
        )]);
        assert!(changes.catalog && changes.mcp);
        assert!(!changes.packages);
        assert!(!classify(&[operation("runtime_file", "runtime/data/unrelated.json")]).catalog);
    }
}
