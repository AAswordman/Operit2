//! Runtime host assembly over platform contracts and the shared virtual filesystem.
#![allow(non_snake_case)]

pub use operit_host_contract::*;
pub mod HostManager;
pub mod BundledAssetSource;
pub mod ProfileTerminalHost;

/// Shared operation and resource diagnostics.
pub mod anr;
pub mod profile;
