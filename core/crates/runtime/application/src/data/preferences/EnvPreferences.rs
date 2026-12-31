use operit_store::ExtensionStore::{ExtensionStore, PackageEnvironment};
use std::collections::BTreeMap;

#[derive(Clone)]
pub struct EnvPreferences {
    store: ExtensionStore,
}

impl EnvPreferences {
    /// Opens package environments through an explicit runtime storage host.
    pub fn withStorage(
        storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            store: ExtensionStore::new(storageHost),
        }
    }

    /// Reads the environment shared by an installation and its subpackages.
    pub async fn getPackageEnvironment(&self, packageName: &str) -> Result<PackageEnvironment, String> {
        self.store.packageEnvironment(packageName).await
    }

    /// Updates explicitly edited keys without replacing unrelated package environment values.
    pub async fn editPackageEnvironment(
        &self,
        packageName: &str,
        changes: BTreeMap<String, Option<String>>,
    ) -> Result<(), String> {
        self.store.editPackageEnvironment(packageName, changes).await
    }

    /// Reads a persisted variable from its explicitly selected package installation.
    pub async fn getEnv(&self, packageName: &str, key: &str) -> Result<Option<String>, String> {
        let environment = self.store.packageEnvironment(packageName).await?;
        Ok(environment.variables.get(key.trim()).cloned())
    }

    /// Writes a variable to its package installation and removes explicitly empty values.
    pub async fn setEnv(&self, packageName: &str, key: &str, value: &str) -> Result<(), String> {
        self.store.editPackageEnvironment(
            packageName,
            BTreeMap::from([(
                key.trim().to_string(),
                (!value.is_empty()).then(|| value.to_string()),
            )]),
        ).await
    }

    /// Removes a variable from its explicitly selected package installation.
    pub async fn removeEnv(&self, packageName: &str, key: &str) -> Result<(), String> {
        self.store.editPackageEnvironment(
            packageName,
            BTreeMap::from([(key.trim().to_string(), None)]),
        ).await
    }
}
