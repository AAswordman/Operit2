#[path = "PluginRegistry.rs"]
pub mod PluginRegistry;

#[path = "BuiltinPluginAssets.rs"]
pub mod BuiltinPluginAssets;

#[path = "BundledExternalSkillAssets.rs"]
pub mod BundledExternalSkillAssets;

pub mod toolbox;

pub mod toolpkg;

#[path = "PluginSnapshot.rs"]
pub(crate) mod PluginSnapshot;
