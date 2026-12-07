//! Host-owned ICE, DTLS and reliable ordered data channels; application authentication stays in Core.
use crate::{HostResult, TcpConnection};
use async_trait::async_trait;
use std::sync::Arc;

/// One cancellable ICE session using a reliable ordered binary data channel.
#[async_trait]
pub trait IceSession: TcpConnection {
    /// Returns local SDP with candidates gathered within the Host's 1500 ms gathering window.
    async fn localDescription(&self) -> HostResult<String>;
    /// Installs the answer on the offering session.
    async fn setRemoteDescription(&self, description: String) -> HostResult<()>;
    /// Waits until the reliable data channel is open, or reports terminal failure.
    async fn waitOpen(&self) -> HostResult<()>;
}

/// Creates an offerer or an answerer without exposing platform networking to shared code.
#[async_trait]
pub trait IceHost: Send + Sync {
    /// Starts candidate gathering; an incoming offer selects the answering role.
    async fn createSession(
        &self,
        stunServers: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>>;

    /// Starts ICE with the time budget of a human-operated signaling exchange.
    async fn createVisualSession(
        &self,
        stunServers: Vec<String>,
        offer: Option<String>,
        _windowMillis: u64,
    ) -> HostResult<Arc<dyn IceSession>> {
        self.createSession(stunServers, offer).await
    }
}
