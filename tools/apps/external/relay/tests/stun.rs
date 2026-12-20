//! Independent RFC 5389 response vectors and malformed packet bounds.
use operit_relay::stun::binding_response;

/// Builds a binding request with a stable transaction id for address-mask assertions.
fn request() -> Vec<u8> {
    vec![
        0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    ]
}

/// Checks type, transaction correlation, port mask and IPv4 XOR address bytes.
#[test]
fn binding_response_encodes_ipv4_xor_mapped_address() {
    let request = request();
    let reply = binding_response(&request, "192.0.2.1:54321".parse().unwrap()).unwrap();
    assert_eq!(&reply[..4], &[1, 1, 0, 12]);
    assert_eq!(&reply[4..20], &request[4..20]);
    assert_eq!(&reply[20..26], &[0, 0x20, 0, 8, 0, 1]);
    assert_eq!(&reply[26..28], &(54321u16 ^ 0x2112).to_be_bytes());
    assert_eq!(&reply[28..], &[192 ^ 0x21, 0 ^ 0x12, 2 ^ 0xa4, 1 ^ 0x42]);
}

/// Checks the IPv6 mask includes both the magic cookie and the transaction id.
#[test]
fn binding_response_encodes_ipv6_xor_mapped_address() {
    let request = request();
    let source: std::net::SocketAddr = "[2001:db8::abcd]:65000".parse().unwrap();
    let reply = binding_response(&request, source).unwrap();
    assert_eq!(&reply[..4], &[1, 1, 0, 24]);
    assert_eq!(&reply[20..26], &[0, 0x20, 0, 20, 0, 2]);
    let std::net::IpAddr::V6(ip) = source.ip() else {
        unreachable!()
    };
    for (index, byte) in ip.octets().iter().enumerate() {
        assert_eq!(reply[28 + index], byte ^ request[4 + index]);
    }
}

/// Drops invalid types, cookies, lengths, oversized packets and unknown mandatory attributes.
#[test]
fn malformed_packets_never_trigger_a_response() {
    let source = "127.0.0.1:1234".parse().unwrap();
    for length in 0..20 {
        assert!(binding_response(&request()[..length], source).is_none());
    }
    for index in [0, 1, 2, 3, 4, 5, 6, 7] {
        let mut invalid = request();
        invalid[index] ^= 0xff;
        assert!(binding_response(&invalid, source).is_none());
    }
    let mut invalid = request();
    invalid[3] = 4;
    invalid.extend_from_slice(&[0, 0x7f, 0, 0]);
    assert!(binding_response(&invalid, source).is_none());
    assert!(binding_response(&vec![0; 1201], source).is_none());
}

/// Verifies an actual UDP binding exchange and transaction correlation on the deployed responder.
#[tokio::test]
async fn udp_binding_exchange_reports_the_real_source_port() {
    let server = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = server.local_addr().unwrap();
    let task = tokio::spawn(operit_relay::stun::serve(server));
    // Drop the sender before the responder runs. Windows reports the closed
    // port as WSAECONNRESET on a subsequent receive.
    let abandoned = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    abandoned.send_to(&request(), address).unwrap();
    drop(abandoned);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!task.is_finished(), "closed client port stopped STUN");

    let client = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    client.send_to(&request(), address).await.unwrap();
    let mut bytes = [0; 64];
    let (length, source) = tokio::time::timeout(std::time::Duration::from_secs(2), client.recv_from(&mut bytes)).await.unwrap().unwrap();
    assert_eq!(source, address);
    assert_eq!(length, 32);
    assert_eq!(&bytes[8..20], &request()[8..20]);
    assert_eq!(u16::from_be_bytes(bytes[26..28].try_into().unwrap()) ^ 0x2112, client.local_addr().unwrap().port());
    task.abort();
}
