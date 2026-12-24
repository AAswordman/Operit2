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
        let (socket, mut mapped) = select_route(targets).await?;
        let SocketAddr::V4(local) = socket.local_addr().ok()? else {
            return None;
        };
        let ip = *local.ip();
        let lease = gateway(ip, NonZeroU16::new(local.port())?).await;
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

/// Group STUN destinations by the OS-selected source address. A mux owns one socket,
/// so never advertise mappings observed on another interface or port.
async fn select_route(servers: Vec<SocketAddrV4>) -> Option<(UdpSocket, Vec<SocketAddrV4>)> {
    let mut routes = std::collections::BTreeMap::<Ipv4Addr, Vec<SocketAddrV4>>::new();
    for server in servers {
        let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
        if route.connect(server).await.is_err() {
            continue;
        }
        if let Ok(SocketAddr::V4(local)) = route.local_addr() {
            routes.entry(*local.ip()).or_default().push(server);
        }
    }
    let mut checks = tokio::task::JoinSet::new();
    for (ip, targets) in routes {
        checks.spawn(async move {
            let socket = UdpSocket::bind((ip, 0)).await.ok()?;
            let mapped = observe(&socket, &targets).await;
            Some((socket, mapped))
        });
    }
    let mut selected = None;
    while let Some(result) = checks.join_next().await {
        if let Ok(Some((socket, mapped))) = result {
            let verified = !mapped.is_empty();
            selected = Some((socket, mapped));
            if verified {
                break;
            }
        }
    }
    selected
}

/// Send every binding before reading replies so a silent target cannot stall its peers.
async fn observe(socket: &UdpSocket, servers: &[SocketAddrV4]) -> Vec<SocketAddrV4> {
    let mut pending = Vec::new();
    for server in servers {
        let mut request = Message::new();
        if request
            .build(&[Box::new(BINDING_REQUEST), Box::new(TransactionId::new())])
            .is_ok()
            && socket.send_to(&request.raw, server).await.is_ok()
        {
            pending.push((SocketAddr::V4(*server), request.transaction_id));
        }
    }
    let sent = pending.len();
    let mut mapped = Vec::new();
    let mut buf = [0; 1280];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(550);
    while !pending.is_empty() {
        let Ok(Ok((n, source))) =
            tokio::time::timeout_at(deadline, socket.recv_from(&mut buf)).await
        else {
            break;
        };
        let mut response = Message::new();
        if response.unmarshal_binary(&buf[..n]).is_err() || response.typ != BINDING_SUCCESS {
            continue;
        }
        let Some(index) = pending
            .iter()
            .position(|(addr, id)| *addr == source && *id == response.transaction_id)
        else {
            continue;
        };
        let mut address = XorMappedAddress::default();
        if address.get_from(&response).is_err() || address.port == 0 {
            continue;
        }
        let std::net::IpAddr::V4(ip) = address.ip else {
            continue;
        };
        pending.swap_remove(index);
        let addr = SocketAddrV4::new(ip, address.port);
        if !mapped.contains(&addr) {
            mapped.push(addr);
        }
    }
    operit_host_api::tryLogHostConsole(
        3,
        "PeerPath",
        &format!(
            "ICE shared port: STUN replies={} distinct mappings={}",
            sent - pending.len(),
            mapped.len()
        ),
    );
    mapped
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
