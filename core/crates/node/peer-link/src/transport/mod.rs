//! 只按 transport 选择 Host 适配，不处理鉴权或配对。
mod bluetooth;
mod http;
mod http_outbox;
mod inbox;
mod network;
mod serial;
mod stream;
mod tcp;
mod websocket;
pub mod relay;

use crate::{
    PeerConnection, PeerEndpoint, PeerLink, PeerListener, PeerListenerCapabilities, PeerTransport,
};
use async_trait::async_trait;
use operit_host_api::HostManager::HostManager;
use std::sync::Arc;

pub struct HostPeerLink {
    networkServers: network::ServerRegistry,
    maxMessageBytes: usize,
}

impl Default for HostPeerLink {
    fn default() -> Self { Self { networkServers: Default::default(), maxMessageBytes: crate::DEFAULT_MAX_PEER_MESSAGE_BYTES } }
}

impl HostPeerLink {
    /// Dials a private relay group using explicit node-local credentials and the configured frame limit.
    pub async fn connectRelay(
        &self,
        host: Arc<HostManager>,
        source: PeerEndpoint,
        target: PeerEndpoint,
        config: &crate::relay_protocol::RelayConfig,
    ) -> Result<Arc<dyn PeerConnection>, String> {
        relay::connect(&host, source, target, self.maxMessageBytes, config).await
    }

    /// Resource policy belongs to the embedding app, not the OS or transport.
    pub fn withMaxMessageBytes(maxMessageBytes: usize) -> Result<Self, String> {
        validateMaxMessageBytes(maxMessageBytes)?;
        Ok(Self { maxMessageBytes, ..Self::default() })
    }

    /// Derives each inbound transport from its installed Host operation contract.
    pub fn listenerCapabilities(host: &HostManager) -> PeerListenerCapabilities {
        let mut transports = Vec::new();
        if let Some(server) = &host.httpServerHost {
            transports.push(PeerTransport::Http);
            if server.supportsWebSocketUpgrade() {
                transports.push(PeerTransport::WebSocket);
            }
        }
        if host.tcpHost.is_some() {
            transports.push(PeerTransport::Tcp);
        }
        // A serial endpoint is a single point-to-point Link carrier.
        // Host operation opens it for outbound connections and for the device
        // side's long-lived accept loop.
        if host.serialPortHost.is_some() {
            transports.push(PeerTransport::Serial);
        }
        if host
            .bluetoothHost
            .as_ref()
            .is_some_and(|host| host.supportsClassicListening())
        {
            transports.push(PeerTransport::Bluetooth);
        }
        PeerListenerCapabilities {
            transports,
            discoveryAdvertisement: host
                .serviceDiscoveryHost
                .as_ref()
                .is_some_and(|discovery| discovery.supportsAdvertisement() || host.httpHost.is_some() || host.httpServerHost.is_some()),
        }
    }
}

#[async_trait]
impl PeerLink for HostPeerLink {
    /// Frames an already negotiated Host ICE session for the peer authentication protocol.
    fn connectIce(&self, source: PeerEndpoint, target: PeerEndpoint, session: Arc<dyn operit_host_api::IceSession>) -> Result<Arc<dyn PeerConnection>, String> {
        Ok(stream::FramedPeerConnection::new(source, target, PeerTransport::Ice,
            Arc::new(IceBytes(session)), self.maxMessageBytes))
    }

    async fn connectRelay(
        &self,
        host: Arc<HostManager>,
        source: PeerEndpoint,
        target: PeerEndpoint,
        config: &crate::relay_protocol::RelayConfig,
    ) -> Result<Arc<dyn PeerConnection>, String> {
        HostPeerLink::connectRelay(self, host, source, target, config).await
    }

    async fn connectRelayInvitation(
        &self,
        host: Arc<HostManager>,
        source: PeerEndpoint,
        target: PeerEndpoint,
        invitation: &crate::relay_protocol::RelayInvitation,
    ) -> Result<Arc<dyn PeerConnection>, String> {
        relay::connect_invitation(&host, source, target, self.maxMessageBytes, invitation).await
    }

    async fn connect(
        &self,
        host: Arc<HostManager>,
        source: PeerEndpoint,
        target: PeerEndpoint,
        transport: PeerTransport,
    ) -> Result<Arc<dyn PeerConnection>, String> {
        match transport {
            PeerTransport::Tcp => tcp::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::Serial => serial::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::Http => http::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::WebSocket => websocket::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::Bluetooth => bluetooth::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::Relay => Err("Relay connections require explicit registration settings".into()),
            PeerTransport::Ice => Err("ICE requires a live signaling exchange".into()),
        }
    }
    /// Rejects unsupported inbound transports before acquiring any Host resource.
    async fn listen(
        &self,
        host: Arc<HostManager>,
        source: PeerEndpoint,
        transport: PeerTransport,
    ) -> Result<Arc<dyn PeerListener>, String> {
        if !Self::listenerCapabilities(&host)
            .transports
            .contains(&transport)
        {
            return Err(format!(
                "Host does not support {transport:?} peer listeners"
            ));
        }
        match transport {
            PeerTransport::Tcp => tcp::listen(&self.networkServers, &host, source, self.maxMessageBytes).await,
            PeerTransport::Serial => serial::listen(&host, source, self.maxMessageBytes).await,
            PeerTransport::Http => http::listen(&self.networkServers, &host, source, self.maxMessageBytes).await,
            PeerTransport::WebSocket => websocket::listen(&self.networkServers, &host, source, self.maxMessageBytes).await,
            PeerTransport::Bluetooth => bluetooth::listen(&host, source, self.maxMessageBytes).await,
            PeerTransport::Relay => Err("Relay receivers require explicit registration settings".into()),
            PeerTransport::Ice => Err("ICE requires a live signaling exchange".into()),
        }
    }
}

/// Host byte-stream carriers for endpoints that do not provide HTTP, WebSocket
/// or Bluetooth Link services. Framing and session protocols are shared.
/// TCP uses a dedicated socket, rather than a shared HTTP/TCP listener.
pub struct StreamHostPeerLink {
    maxMessageBytes: usize,
}
impl StreamHostPeerLink {
    pub fn withMaxMessageBytes(maxMessageBytes: usize) -> Result<Self, String> {
        validateMaxMessageBytes(maxMessageBytes)?;
        Ok(Self { maxMessageBytes })
    }
}
fn validateMaxMessageBytes(maxMessageBytes: usize) -> Result<(), String> {
    if maxMessageBytes == 0 || maxMessageBytes > (u32::MAX as usize).saturating_sub(12) {
        return Err("Peer message byte limit is outside the framing range".into());
    }
    Ok(())
}
#[async_trait]
impl PeerLink for StreamHostPeerLink {
    fn supportsTransport(&self, transport: PeerTransport) -> bool {
        matches!(transport, PeerTransport::Tcp | PeerTransport::Serial)
    }
    fn listenerCapabilities(&self, host: &HostManager) -> PeerListenerCapabilities {
        PeerListenerCapabilities {
            transports: [
                (host.tcpHost.is_some(), PeerTransport::Tcp),
                (host.serialPortHost.is_some(), PeerTransport::Serial),
            ].into_iter().filter_map(|(installed, transport)| installed.then_some(transport)).collect(),
            discoveryAdvertisement: host.serviceDiscoveryHost.as_ref()
                .is_some_and(|discovery| discovery.supportsAdvertisement() || host.httpHost.is_some()),
        }
    }
    async fn connect(
        &self, host: Arc<HostManager>, source: PeerEndpoint, target: PeerEndpoint,
        transport: PeerTransport,
    ) -> Result<Arc<dyn PeerConnection>, String> {
        match transport {
            PeerTransport::Tcp => tcp::connect(&host, source, target, self.maxMessageBytes).await,
            PeerTransport::Serial => serial::connect(&host, source, target, self.maxMessageBytes).await,
            _ => Err(format!("Stream Link does not support {transport:?}")),
        }
    }
    async fn listen(
        &self, host: Arc<HostManager>, source: PeerEndpoint, transport: PeerTransport,
    ) -> Result<Arc<dyn PeerListener>, String> {
        match transport {
            PeerTransport::Tcp => tcp::listenDedicated(&host, source, self.maxMessageBytes).await,
            PeerTransport::Serial => serial::listen(&host, source, self.maxMessageBytes).await,
            _ => Err(format!("Stream Link does not support {transport:?} peer listeners")),
        }
    }
}

pub(crate) use stream::serialFrameCounters;

struct IceBytes(Arc<dyn operit_host_api::IceSession>);

#[async_trait]
impl stream::ByteConnection for IceBytes {
    /// Writes ordered bytes over the negotiated data channel.
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.write(bytes).await.map_err(|e| e.to_string())
    }
    /// Reads the next ordered Host chunk.
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        self.0.read().await.map_err(|e| e.to_string())
    }
    /// Releases the data channel and its ICE sockets.
    async fn close(&self) {
        self.0.close().await;
    }
}
