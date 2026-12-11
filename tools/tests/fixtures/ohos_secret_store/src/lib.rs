#![allow(non_snake_case, unexpected_cfgs, dead_code)]
extern crate self as operit_host_api;

#[derive(Debug)]
pub struct HostError(String);
impl HostError {
    /// Mirrors the real Host error constructor for the isolated source test.
    pub fn new(value: impl Into<String>) -> Self { Self(value.into()) }
}
impl From<std::io::Error> for HostError {
    /// Mirrors conversion of filesystem failures at the Host boundary.
    fn from(value: std::io::Error) -> Self { Self(value.to_string()) }
}
pub type HostResult<T> = Result<T, HostError>;
pub trait HostSecretStore: Send + Sync {
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>>;
    fn writeSecret(&self, key: &str, value: &[u8]) -> HostResult<()>;
    fn deleteSecret(&self, key: &str) -> HostResult<()>;
}
#[cfg(any(test, target_env = "ohos"))]
#[path = "../../../../../hosts/ohos/src/secrets.rs"]
mod secrets;
