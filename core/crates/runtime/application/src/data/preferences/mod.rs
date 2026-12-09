//! Runtime-owned preference managers require the owner's explicit storage host.
//!
//! Construct these managers from the runtime's HostManager at service assembly and
//! retain or clone them for later work. Derive related managers from that same owner.
//! An ambient `getInstance()` or `default()` cannot identify the owning runtime when
//! several identities share a process, so these managers do not expose those factories.
#![allow(non_snake_case)]

#[path = "AgreementPreferences.rs"]
pub mod AgreementPreferences;
#[path = "AndroidPermissionPreferences.rs"]
pub mod AndroidPermissionPreferences;
#[path = "ApiPreferences.rs"]
pub mod ApiPreferences;
#[path = "CodexAuthPreferences.rs"]
pub mod CodexAuthPreferences;
#[path = "CustomEmojiPreferences.rs"]
pub mod CustomEmojiPreferences;
#[path = "EnvPreferences.rs"]
pub mod EnvPreferences;
#[path = "ExternalHttpApiPreferences.rs"]
pub mod ExternalHttpApiPreferences;
#[path = "FreeUsagePreferences.rs"]
pub mod FreeUsagePreferences;
#[path = "FunctionalConfigManager.rs"]
pub mod FunctionalConfigManager;
#[path = "GitHubAuthBus.rs"]
pub mod GitHubAuthBus;
#[path = "GitHubAuthPreferences.rs"]
pub mod GitHubAuthPreferences;
#[path = "ModelConfigManager.rs"]
pub mod ModelConfigManager;
#[path = "ModelSpecResolver.rs"]
pub(crate) mod ModelSpecResolver;
#[path = "PreferenceStorageManager.rs"]
pub mod PreferenceStorageManager;
#[path = "PreferenceSpaceMerge.rs"]
pub(crate) mod PreferenceSpaceMerge;
#[path = "PromptVersionManager.rs"]
pub mod PromptVersionManager;
#[path = "RemoteAnnouncementPreferences.rs"]
pub mod RemoteAnnouncementPreferences;
#[path = "SkillVisibilityPreferences.rs"]
pub mod SkillVisibilityPreferences;
#[path = "SttConfigManager.rs"]
pub mod SttConfigManager;
#[path = "ThemeAppearanceMigration.rs"]
pub(crate) mod ThemeAppearanceMigration;
#[path = "ThemeConfigManager.rs"]
pub mod ThemeConfigManager;
#[path = "ThemePreferenceSnapshot.rs"]
pub mod ThemePreferenceSnapshot;
#[path = "TtsConfigManager.rs"]
pub mod TtsConfigManager;
#[path = "UserPreferencesManager.rs"]
pub mod UserPreferencesManager;
#[path = "WaifuPreferences.rs"]
pub mod WaifuPreferences;
#[path = "WakeWordPreferences.rs"]
pub mod WakeWordPreferences;

pub use AgreementPreferences::*;
pub use AndroidPermissionPreferences::*;
pub use ApiPreferences::*;
pub use CustomEmojiPreferences::*;
pub use EnvPreferences::*;
pub use ExternalHttpApiPreferences::*;
pub use FreeUsagePreferences::*;
pub use FunctionalConfigManager::*;
pub use GitHubAuthBus::*;
pub use GitHubAuthPreferences::*;
pub use ModelConfigManager::*;
pub use PreferenceStorageManager::*;
pub use PromptVersionManager::*;
pub use RemoteAnnouncementPreferences::*;
pub use SkillVisibilityPreferences::*;
pub use SttConfigManager::*;
pub use ThemeConfigManager::*;
pub use ThemePreferenceSnapshot::validateThemePreferenceSnapshot;
pub use TtsConfigManager::*;
pub use UserPreferencesManager::*;
pub use WaifuPreferences::*;
pub use WakeWordPreferences::*;

#[path = "SidebarDockPreferences.rs"]
pub(crate) mod SidebarDockPreferences;
#[path = "ProviderQuotaPreferences.rs"]
pub mod ProviderQuotaPreferences;
#[path = "OnboardingPreferences.rs"]
pub(crate) mod OnboardingPreferences;
#[path = "BuiltinPluginPreferences.rs"]
pub(crate) mod BuiltinPluginPreferences;
