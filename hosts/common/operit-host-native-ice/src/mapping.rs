//! A dedicated IPv4 ICE socket for networks where the normal per-server bindings fail.
//! Only deployment STUN targets are contacted. The gateway lease never maps a Link listener.
use std::{
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    num::NonZeroU16,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::{lookup_host, UdpSocket},
    time::timeout,
};
use webrtc::{
    api::setting_engine::SettingEngine,
    ice::{
        udp_mux::{UDPMux, UDPMuxDefault, UDPMuxParams},
        udp_network::UDPNetwork,
        url::{SchemeType, Url},
    },
    stun::{
        agent::TransactionId,
        message::{Getter, Message, BINDING_REQUEST, BINDING_SUCCESS},
        xoraddr::XorMappedAddress,
    },
};

pub(super) struct Binding {
    mux: Arc<UDPMuxDefault>,
    _lease: Option<Lease>,
    mapped: Vec<SocketAddrV4>,
    runtime: tokio::runtime::Handle,
}

impl Drop for Binding {
    /// Stop the mux worker even when the caller cancels an in-flight negotiation.
    fn drop(&mut self) {
        let mux = self.mux.clone();
        self.runtime.spawn(async move {
            let _ = mux.close().await;
        });
    }
}

/// Own the lease from the moment it is requested, including cancellation during discovery.
struct Lease {
    client: portmapper::Client,
    runtime: tokio::runtime::Handle,
}

impl Drop for Lease {
    /// Deactivation enqueues deletion. Keep the service alive briefly to send it.
    fn drop(&mut self) {
        let client = self.client.clone();
        client.deactivate();
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            drop(client);
        });
    }
}

impl Binding {
    /// Reuse the exact same ephemeral port for gateway mapping, STUN and WebRTC.
    pub(super) async fn gather(urls: &[String], settings: &mut SettingEngine) -> Option<Self> {
        let targets = timeout(Duration::from_secs(2), targets(urls)).await.ok()?;
        let first = targets.first()?;
        let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
        route.connect(first).await.ok()?;
        let SocketAddr::V4(local) = route.local_addr().ok()? else {
            return None;
        };
        let ip = *local.ip();
        let socket = UdpSocket::bind((ip, 0)).await.ok()?;
        let port = NonZeroU16::new(socket.local_addr().ok()?.port())?;
        let (mut mapped, lease) = tokio::join!(observe(&socket, &targets), gateway(ip, port));
        if let Some((_, addr)) = &lease {
            if !mapped.contains(addr) {
                mapped.push(*addr);
            }
        }
        let mux = UDPMuxDefault::new(UDPMuxParams::new(socket));
        settings.set_udp_network(UDPNetwork::Muxed(mux.clone()));
        settings.set_ip_filter(Box::new(move |candidate| candidate == ip));
        Some(Self {
            mux,
            mapped,
            _lease: lease.map(|(lease, _)| lease),
            runtime: tokio::runtime::Handle::current(),
        })
    }

    /// Muxed WebRTC sockets gather host candidates only. Advertise the verified mappings
    /// in the same media section without changing ICE credentials or the DTLS fingerprint.
    pub(super) fn advertise(&self, sdp: String) -> String {
        let Some(host) = sdp.lines().find(|line| line.starts_with("a=candidate:")) else {
            return sdp;
        };
        let fields: Vec<_> = host.split_ascii_whitespace().collect();
        let [_, component, _, _, ip, port, "typ", "host", ..] = fields.as_slice() else {
            return sdp;
        };
        let mut lines = host.to_owned();
        for (i, addr) in self.mapped.iter().enumerate() {
            use std::fmt::Write;
            let _ = write!(lines, "\r\na=candidate:map{i} {component} udp 1694498815 {} {} typ srflx raddr {ip} rport {port}", addr.ip(), addr.port());
        }
        sdp.replacen(host, &lines, 1)
    }
}

/// Expand multi-address deployment names, ignoring duplicate STUN entries and TLS origins.
async fn targets(urls: &[String]) -> Vec<SocketAddrV4> {
    let mut servers = Vec::new();
    for raw in urls.iter().take(4) {
        let Ok(url) = Url::parse_url(raw) else {
            continue;
        };
        if url.scheme != SchemeType::Stun {
            continue;
        }
        let Ok(addresses) = lookup_host((url.host.as_str(), url.port)).await else {
            continue;
        };
        for addr in addresses {
            if let SocketAddr::V4(v4) = addr {
                if !servers.contains(&v4) {
                    servers.push(v4);
                }
                if servers.len() == 4 {
                    return servers;
                }
            }
        }
    }
    servers
}

/// Compare mappings from one port. A single response cannot establish NAT behavior.
async fn observe(socket: &UdpSocket, servers: &[SocketAddrV4]) -> Vec<SocketAddrV4> {
    let mut mapped = Vec::new();
    let mut responses = 0;
    for server in servers {
        if let Ok(Some(addr)) = timeout(Duration::from_millis(550), binding(socket, *server)).await
        {
            responses += 1;
            if !mapped.contains(&addr) {
                mapped.push(addr);
            }
        }
    }
    operit_host_api::tryLogHostConsole(
        3,
        "PeerPath",
        &format!(
            "ICE shared port: STUN replies={responses} distinct mappings={}",
            mapped.len()
        ),
    );
    mapped
}

/// Match both responder and transaction so late replies cannot be attributed to another target.
async fn binding(socket: &UdpSocket, server: SocketAddrV4) -> Option<SocketAddrV4> {
    let mut request = Message::new();
    request
        .build(&[Box::new(BINDING_REQUEST), Box::new(TransactionId::new())])
        .ok()?;
    socket.send_to(&request.raw, server).await.ok()?;
    let mut buf = [0; 1280];
    loop {
        let (n, source) = socket.recv_from(&mut buf).await.ok()?;
        if source != SocketAddr::V4(server) {
            continue;
        }
        let mut response = Message::new();
        if response.unmarshal_binary(&buf[..n]).is_err()
            || response.transaction_id != request.transaction_id
            || response.typ != BINDING_SUCCESS
        {
            continue;
        }
        let mut mapped = XorMappedAddress::default();
        mapped.get_from(&response).ok()?;
        let std::net::IpAddr::V4(ip) = mapped.ip else {
            return None;
        };
        return Some(SocketAddrV4::new(ip, NonZeroU16::new(mapped.port)?.get()));
    }
}

/// Request a renewable UDP lease only on a private route with a responding gateway.
async fn gateway(ip: Ipv4Addr, port: NonZeroU16) -> Option<(Lease, SocketAddrV4)> {
    if !ip.is_private() {
        return None;
    }
    let client = portmapper::Client::default();
    let Ok(Ok(Ok(available))) = timeout(Duration::from_secs(2), client.probe()).await else {
        return None;
    };
    if !(available.pcp || available.nat_pmp || available.upnp) {
        return None;
    }
    let mut changes = client.watch_external_address();
    let lease = Lease {
        client,
        runtime: tokio::runtime::Handle::current(),
    };
    lease.client.update_local_port(port);
    let mapped = timeout(Duration::from_secs(2), changes.wait_for(Option::is_some))
        .await
        .ok()?
        .ok()?;
    let address = (*mapped)?;
    operit_host_api::tryLogHostConsole(3, "PeerPath", "ICE gateway UDP lease acquired");
    Some((lease, address))
}
