#[path = "ActivityLifecycleManager.rs"]
pub mod ActivityLifecycleManager;

#[path = "ForegroundServiceCompat.rs"]
pub mod ForegroundServiceCompat;

#[path = "OperitApplication.rs"]
pub mod OperitApplication;
pub mod StorageUsage;

pub(crate) mod NodeIdentityReplacement;

#[path = "MarketInstallSupport.rs"]
mod MarketInstallSupport;

#[path = "ExtensionCatalogSupport.rs"]
pub mod ExtensionCatalogSupport;

#[path = "SyncConsistency.rs"]
mod SyncConsistency;

#[path = "ApplicationUpdate.rs"]
pub mod ApplicationUpdate;
