//! Minimal RFC 5389 binding responder. No application payload or client registry.
use std::{io, net::SocketAddr};
use tokio::net::UdpSocket;
const COOKIE: u32 = 0x2112a442;

/// Returns a bounded XOR-MAPPED-ADDRESS response for a valid unauthenticated binding request.
pub fn binding_response(request: &[u8], source: SocketAddr) -> Option<Vec<u8>> {
    if request.len() < 20
        || request.len() > 1200
        || request[..2] != [0, 1]
        || request[4..8] != COOKIE.to_be_bytes()
        || u16::from_be_bytes(request[2..4].try_into().ok()?) as usize != request.len() - 20
        || (request.len() - 20) % 4 != 0
    {
        return None;
    }
    let mut offset = 20;
    while offset < request.len() {
        if offset + 4 > request.len() {
            return None;
        }
        let kind = u16::from_be_bytes(request[offset..offset + 2].try_into().ok()?);
        let length = u16::from_be_bytes(request[offset + 2..offset + 4].try_into().ok()?) as usize;
        if kind < 0x8000 && !matches!(kind, 0x0006 | 0x0008 | 0x0014 | 0x0015 | 0x0024 | 0x0025) {
            return None;
        }
        offset = offset.checked_add(4 + ((length + 3) & !3))?;
        if offset > request.len() {
            return None;
        }
    }
    let mut value = vec![0, if source.is_ipv4() { 1 } else { 2 }];
    value.extend_from_slice(&(source.port() ^ (COOKIE >> 16) as u16).to_be_bytes());
    let mut mask = COOKIE.to_be_bytes().to_vec();
    mask.extend_from_slice(&request[8..20]);
    let ip = match source.ip() {
        std::net::IpAddr::V4(ip) => ip.octets().to_vec(),
        std::net::IpAddr::V6(ip) => ip.octets().to_vec(),
    };
    value.extend(ip.iter().zip(mask).map(|(byte, mask)| byte ^ mask));
    let mut response = vec![1, 1];
    response.extend_from_slice(&((value.len() + 4) as u16).to_be_bytes());
    response.extend_from_slice(&request[4..20]);
    response.extend_from_slice(&[0, 0x20]);
    response.extend_from_slice(&(value.len() as u16).to_be_bytes());
    response.extend_from_slice(&value);
    Some(response)
}

// Windows can report a closed destination port on the next UDP receive.
fn is_datagram_error(error: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(
        error.kind(),
        ConnectionReset
            | ConnectionRefused
            | ConnectionAborted
            | NotConnected
            | Interrupted
            | WouldBlock
            | TimedOut
            | HostUnreachable
            | NetworkUnreachable
    ) || (cfg!(windows) && error.raw_os_error() == Some(10040)) // WSAEMSGSIZE
}

/// Serves binding requests with bounded output and no persistent client state.
pub async fn serve(socket: UdpSocket) -> io::Result<()> {
    let mut packet = [0u8; 1201];
    let mut window = tokio::time::Instant::now();
    let mut remaining = 1000;
    loop {
        let (size, source) = match socket.recv_from(&mut packet).await {
            Ok(received) => received,
            Err(error) if is_datagram_error(&error) => continue,
            Err(error) => return Err(error),
        };
        if window.elapsed().as_secs() >= 1 {
            window = tokio::time::Instant::now();
            remaining = 1000;
        }
        if remaining == 0 {
            continue;
        }
        if let Some(response) = binding_response(&packet[..size], source) {
            remaining -= 1;
            if let Err(error) = socket.send_to(&response, source).await {
                if !is_datagram_error(&error) {
                    return Err(error);
                }
            }
        }
    }
}
