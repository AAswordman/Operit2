#![allow(non_snake_case)]

#[path = "SqlChatSyncStore.rs"]
pub mod SqlChatSyncStore;

pub use SqlChatSyncStore::*;

/// Business domains shared by Space exchange and transaction application.
pub const SPACE_SYNC_DOMAINS: &[&str] = &[
    "preferences",
    CHAT_SYNC_DOMAIN,
    crate::CoreNodeBindingStore::BINDING_SYNC_DOMAIN,
    crate::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN,
    crate::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN,
    crate::PluginStorage::PLUGIN_STORAGE_SYNC_DOMAIN,
    crate::repository::UsageStatisticsStore::USAGE_SYNC_DOMAIN,
];
