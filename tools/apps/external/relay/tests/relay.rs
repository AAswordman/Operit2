//! Real sockets verify that the relay forwards opaque data and owns no device-space state.
use futures_util::{SinkExt, StreamExt};
use operit_relay::Relay;
use operit_relay_protocol::{self as wire, Request, Response};
use std::time::Duration;
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const TOKEN: &str = "test-registration-token-123456789";

struct Server {
    url: String,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    /// Stops the test server when its scenario finishes.
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Starts an isolated relay on an ephemeral loopback port.
async fn server() -> Server {
    serve(Relay::new(TOKEN.into()).unwrap().router()).await
}

/// Starts a relay with the caller's access policy.
async fn serve(router: axum::Router) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}{}", listener.local_addr().unwrap(), wire::PATH);
    let task = tokio::spawn(async move { axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap() });
    Server { url, task }
}

/// Embedded callers that omit transport metadata still support v3.
#[tokio::test]
async fn embedded_router_does_not_require_address_extensions() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}{}", listener.local_addr().unwrap(), wire::PATH);
    let router = Relay::new(TOKEN.into()).unwrap().router();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let server = Server { url, task };
    let _lease = receiver(&server.url, &wire::digest("test", "embedded")).await;
}

/// Reads one management response over the same listener as the data plane.
async fn admin(server: &Server, action: &str, token: &str, status: u16) -> String {
    let address = server.url.strip_prefix("ws://").unwrap().strip_suffix(wire::PATH).unwrap();
    let mut socket = TcpStream::connect(address).await.unwrap();
    let request = format!("{action} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n");
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(3), socket.read_to_string(&mut response)).await.unwrap().unwrap();
    assert!(response.starts_with(&format!("HTTP/1.1 {status} ")));
    response.split_once("\r\n\r\n").unwrap().1.to_owned()
}

/// Maintenance rejects new leases and dials without touching established pipes.
#[tokio::test]
async fn standalone_admin_controls_admission_without_directory_access() {
    let key = wire::digest("test", "admin");
    admin(&server().await, "GET /admin", &key, 404).await;
    assert!(Relay::new(key.clone()).unwrap().admin_router(&key).is_err());
    let server = serve(Relay::new(TOKEN.into()).unwrap().admin_router(&key).unwrap()).await;
    admin(&server, "PUT /admin/paused/true", TOKEN, 401).await;
    let secret = wire::digest("test", "receiver");
    let mut listener = receiver(&server.url, &secret).await;
    let (mut left, mut right, _) = pipe(&server.url, &mut listener, &secret).await;
    let snapshot = admin(&server, "PUT /admin/paused/true", &key, 200).await;
    assert_eq!(serde_json::from_str::<serde_json::Value>(&snapshot).unwrap(), serde_json::json!({
        "paused":true, "groups":1, "groupLimit":256, "sockets":3, "socketLimit":1024, "pending":0, "receivers":1
    }));
    for command in [listen(&secret, TOKEN), dial(&secret)] {
        let mut rejected = request(&server.url, command).await;
        assert!(matches!(response(&mut rejected).await, Response::Error { code } if code == "RELAY_PAUSED"));
    }
    transfer(&mut left, &mut right, vec![42]).await;
    admin(&server, "PUT /admin/paused/false", &key, 200).await;
    let _ = pipe(&server.url, &mut listener, &secret).await;
}

/// Operator-only telemetry distinguishes groups and excludes all connection capabilities.
#[tokio::test]
async fn private_telemetry_tracks_live_and_closed_pipes() {
    let key = wire::digest("test", "operator");
    let mut relay = Relay::new(TOKEN.into()).unwrap();
    let console = serve(relay.admin_only(&key).unwrap()).await;
    let server = serve(relay.router()).await;
    admin(&server, "GET /admin/details", &key, 404).await;
    admin(&console, "GET /admin/details", TOKEN, 401).await;
    let group = wire::digest("discovery-group", "家");
    let other = wire::digest("discovery-group", "other");
    let secret = wire::digest("test", "private");
    let mut listener = group_receiver(&server.url, &group, &secret, "First device").await;
    let _second = group_receiver(&server.url, &other, &secret, "Second device").await;
    let (mut left, mut right, ticket) = pipe(&server.url, &mut listener, &secret).await;
    transfer(&mut left, &mut right, vec![4; 197]).await;
    transfer(&mut right, &mut left, vec![1; 83]).await;
    let body = admin(&console, "GET /admin/details", &key, 200).await;
    for private in [TOKEN, &secret, &ticket, &key] {
        assert!(!body.contains(private));
    }
    let details: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(details["summary"]["groups"], 2);
    assert_eq!(details["bytes"], serde_json::json!([197,83]));
    let flows = details["sessions"].as_array().unwrap();
    assert_eq!(flows.len(), 3);
    let pipe = flows.iter().find(|x| x["session"]["mode"]=="relay").unwrap();
    assert_eq!(pipe["session"]["group"], group);
    assert_eq!(pipe["session"]["device"], "First device");
    for field in ["source","peer"] {
        assert!(pipe["session"][field].as_str().unwrap().starts_with("127.0.0.1:"));
    }
    assert_eq!(pipe["bytes"], details["bytes"]);
    left.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let body = admin(&console, "GET /admin/details", &key, 200).await;
            let current: serde_json::Value = serde_json::from_str(&body).unwrap();
            if current["sessions"].as_array().unwrap().len() == 2 {
                assert_eq!(current["completed"][&group][1], details["bytes"]);
                assert_eq!(current["bytes"], details["bytes"]);
                assert_eq!(current["events"][0]["kind"], "close");
                break;
            }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
}

/// One workspace grant cannot cross discovery groups, and revocation closes the live relay pipe.
#[tokio::test]
async fn managed_grant_scopes_discovery_and_interrupts_existing_connections() {
    let directory = std::env::temp_dir().join(format!("operit-relay-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let group = wire::digest("discovery-group", "家");
    let grant = directory.join(&group);
    std::fs::write(&grant, wire::digest("workspace-access", TOKEN)).unwrap();
    let managed = Relay::managed(directory.clone()).unwrap();
    assert!(managed.clone().admin_router(&wire::digest("test", "admin")).is_err());
    let relay = serve(managed.router()).await;
    let mut outsider = request(&relay.url, Request::Discover {
        version: wire::VERSION, group: wire::digest("discovery-group", "other"), token: TOKEN.into(),
    }).await;
    assert!(matches!(response(&mut outsider).await, Response::Error { code } if code == "REGISTRATION_DENIED"));
    let secret = wire::digest("test", "managed-receiver");
    let mut listener = group_receiver(&relay.url, &group, &secret, "Managed device").await;
    let (mut caller, mut receiver, _) = pipe(&relay.url, &mut listener, &secret).await;
    transfer(&mut caller, &mut receiver, vec![1]).await;
    std::fs::remove_file(grant).unwrap();
    std::fs::remove_dir(directory).unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(4), caller.next()).await.unwrap();
    assert!(matches!(closed, None | Some(Ok(Message::Close(_))) | Some(Err(_))));
}

/// A QR can reach its receiver without exposing a deployment or group credential.
#[tokio::test]
async fn enrollment_separates_discovery_from_short_lived_qr_dialing() {
    let server = server().await;
    let group = wire::digest("discovery-group", "家");
    let secret = wire::digest("test", "pairing-receiver");
    let endpoint = wire::digest("receiver", &secret);
    let enrollment = |token: String| Request::Enrollment {
        version: wire::VERSION, token, group: group.clone(),
    };
    let mut request_grant = request(&server.url, enrollment(TOKEN.into())).await;
    let Response::Enrollment { token } = response(&mut request_grant).await else { panic!("missing group grant"); };
    assert_ne!(token, TOKEN);
    let grant = wire::RelayEnrollment { server: "wss://relay.example.com".into(), accessToken: token, discoveryToken: "家".into() };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let invite = grant.invitation(&endpoint, now + 120);
    let dial = |token: String, endpoint: String| Request::Dial {
        version: wire::VERSION, token, group: group.clone(), endpoint,
    };
    for command in [
        enrollment(invite.token.clone()),
        Request::Discover { version: wire::VERSION, token: invite.token.clone(), group: group.clone() },
        Request::Discover { version: wire::VERSION, token: grant.accessToken.clone(), group: "0".repeat(64) },
        dial(invite.token.clone(), "1".repeat(64)),
        dial(grant.invitation(&endpoint, now).token, endpoint.clone()),
    ] {
        let mut socket = request(&server.url, command).await;
        assert!(matches!(response(&mut socket).await, Response::Error { code } if code == "REGISTRATION_DENIED"));
    }
    let mut listener = group_receiver(&server.url, &group, &secret, "Source").await;
    let mut caller = request(&server.url, dial(invite.token, endpoint)).await;
    let Response::Incoming { ticket } = response(&mut listener).await else { panic!("missing receiver ticket"); };
    let mut destination = request(&server.url, Request::Accept {
        version: wire::VERSION, token: TOKEN.into(), group: group.clone(), ticket,
    }).await;
    assert!(matches!(response(&mut caller).await, Response::Ready));
    assert!(matches!(response(&mut destination).await, Response::Ready));
    transfer(&mut caller, &mut destination, vec![42]).await;
    let mut discovery = request(&server.url, Request::Discover {
        version: wire::VERSION, token: grant.accessToken, group,
    }).await;
    assert!(matches!(response(&mut discovery).await, Response::Device { .. }));
    assert!(matches!(response(&mut discovery).await, Response::Discovered));
}

/// Registers explicit group metadata while keeping the test receiver secret independent of its token.
async fn group_receiver(url: &str, group: &str, secret: &str, name: &str) -> Socket {
    let mut socket = request(url, Request::Listen {
        version: wire::VERSION, group: group.into(), token: TOKEN.into(), receiver: secret.into(),
        identity: Some(wire::DeviceIdentity { nodeId: "same-device-id".into(), displayName: name.into() }),
    }).await;
    assert!(matches!(response(&mut socket).await, Response::Listening));
    socket
}

/// Requires a strong deployment access credential independently of user-chosen groups.
#[test]
fn server_access_token_is_required_and_bounded() {
    for invalid in ["".into(), "short".into(), "x".repeat(257)] {
        assert!(Relay::new(invalid).is_err());
    }
    assert!(Relay::new(TOKEN.into()).is_ok());
}

/// Identical receiver keys and node IDs cannot replace or remove another group's registration.
#[tokio::test]
async fn groups_have_independent_directories_and_receiver_ownership() {
    let other = wire::digest("group", "other");
    let server = server().await;
    let secret = wire::digest("test", "same-receiver-key");
    let mut first = group_receiver(&server.url, &wire::digest("discovery-group", "家"), &secret, "First group").await;
    let mut second = group_receiver(&server.url, &other, &secret, "Second group").await;
    for (group, name) in [(wire::digest("discovery-group", "家"), "First group"), (other.clone(), "Second group")] {
        let mut query = request(&server.url, Request::Discover { version: wire::VERSION, group, token: TOKEN.into() }).await;
        let Response::Device { device } = response(&mut query).await else { panic!("Missing own device") };
        assert_eq!(device.identity.displayName, name);
        assert_eq!(device.endpoint, wire::digest("receiver", &secret));
        assert!(matches!(response(&mut query).await, Response::Discovered));
    }
    // An A-group dial still reaches A after B registered exactly the same receiver key.
    let (mut left, mut right, _) = pipe(&server.url, &mut first, &secret).await;
    left.send(Message::Binary(vec![1, 2, 3])).await.unwrap();
    assert_eq!(right.next().await.unwrap().unwrap(), Message::Binary(vec![1, 2, 3]));
    second.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let mut query = request(&server.url, Request::Discover { version: wire::VERSION, group: other.clone(), token: TOKEN.into() }).await;
            if matches!(response(&mut query).await, Response::Discovered) { break; }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
    let _ = pipe(&server.url, &mut first, &secret).await;
    first.close(None).await.unwrap();
}

/// Known foreign handles and tickets do not authorize ordinary or ICE connections across groups.
#[tokio::test]
async fn groups_reject_cross_token_dial_and_ticket_acceptance() {
    let other = wire::digest("group", "other");
    let server = server().await;
    let secret = wire::digest("test", "private-receiver");
    let endpoint = wire::digest("receiver", &secret);
    let mut listener = group_receiver(&server.url, &wire::digest("discovery-group", "家"), &secret, "Private device").await;
    let mut query = request(&server.url, Request::Discover { version: wire::VERSION, group: other.clone(), token: TOKEN.into() }).await;
    assert!(matches!(response(&mut query).await, Response::Discovered));
    for ice in [false, true] {
        let command = if ice { Request::DialIce { version: wire::VERSION, group: other.clone(), token: TOKEN.into(), endpoint: endpoint.clone() } }
            else { Request::Dial { version: wire::VERSION, group: other.clone(), token: TOKEN.into(), endpoint: endpoint.clone() } };
        let mut denied = request(&server.url, command).await;
        assert!(matches!(response(&mut denied).await, Response::Error { code } if code == "RECEIVER_OFFLINE"));
        let command = if ice { Request::DialIce { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), endpoint: endpoint.clone() } }
            else { Request::Dial { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), endpoint: endpoint.clone() } };
        let mut dialing = request(&server.url, command).await;
        let Response::Incoming { ticket } = response(&mut listener).await else { panic!("Missing own ticket") };
        for (token, group, expected) in [(TOKEN, other.clone(), "TICKET_EXPIRED"), ("unknown-token", wire::digest("discovery-group", "家"), "REGISTRATION_DENIED")] {
            let command = if ice { Request::AcceptIce { version: wire::VERSION, group: group.clone(), token: token.into(), ticket: ticket.clone() } }
                else { Request::Accept { version: wire::VERSION, group: group.clone(), token: token.into(), ticket: ticket.clone() } };
            let mut denied = request(&server.url, command).await;
            assert!(matches!(response(&mut denied).await, Response::Error { code }
                if code == expected));
        }
        // A rejected foreign accept must not consume the correct group's one-use ticket.
        let command = if ice { Request::AcceptIce { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), ticket } }
            else { Request::Accept { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), ticket } };
        let mut accepted = request(&server.url, command).await;
        for socket in [&mut dialing, &mut accepted] {
            assert!(matches!(response(socket).await, Response::Ready | Response::Negotiate { .. }));
        }
        dialing.send(Message::Binary(vec![42])).await.unwrap();
        assert_eq!(accepted.next().await.unwrap().unwrap(), Message::Binary(vec![42]));
    }
    for command in [
        Request::Dial { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: "unknown".into(), endpoint: endpoint.clone() },
        Request::DialIce { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: "unknown".into(), endpoint },
    ] {
        let mut denied = request(&server.url, command).await;
        assert!(matches!(response(&mut denied).await, Response::Error { code } if code == "REGISTRATION_DENIED"));
    }
}

/// Old unscoped preludes cannot bypass group authorization on the new protocol endpoint.
#[tokio::test]
async fn tokenless_connection_requests_are_rejected() {
    let server = server().await;
    for kind in ["dial", "dialIce", "accept", "acceptIce"] {
        let (mut socket, _) = connect_async(&server.url).await.unwrap();
        let key = if kind == "dial" || kind == "dialIce" { "endpoint" } else { "ticket" };
        let mut request = serde_json::json!({ "type": kind, "version": wire::VERSION, "group": wire::digest("discovery-group", "家") });
        request[key] = wire::digest("test", "handle").into();
        socket.send(Message::Binary(wire::encode(&request).unwrap())).await.unwrap();
        assert!(matches!(response(&mut socket).await, Response::Error { code } if code == "INVALID_REQUEST"));
    }
}

/// Server access is required even when the caller knows a valid discovery group.
#[tokio::test]
async fn discovery_groups_never_replace_server_authorization() {
    let server = server().await;
    let group = wire::digest("discovery-group", "家");
    for command in [
        Request::Discover { version: wire::VERSION, token: "wrong".into(), group: group.clone() },
        Request::Listen { version: wire::VERSION, token: "wrong".into(), group: group.clone(),
            receiver: wire::digest("test", "receiver"), identity: None },
        Request::Discover { version: wire::VERSION, token: TOKEN.into(), group: "".into() },
    ] {
        let mut socket = request(&server.url, command).await;
        assert!(matches!(response(&mut socket).await, Response::Error { code }
            if code == "REGISTRATION_DENIED" || code == "INVALID_GROUP"));
    }
    // Unregistered arbitrary groups are valid empty directories; queries do not allocate leases.
    for i in 0..260 {
        let mut socket = request(&server.url, Request::Discover { version: wire::VERSION, token: TOKEN.into(),
            group: wire::digest("discovery-group", &i.to_string()) }).await;
        assert!(matches!(response(&mut socket).await, Response::Discovered));
    }
    let _ = group_receiver(&server.url, &group, &wire::digest("test", "receiver"), "Home").await;
}

/// Opens and sends one versioned control request.
async fn request(url: &str, request: Request) -> Socket {
    let (mut socket, _) = connect_async(url).await.unwrap();
    socket.send(Message::Binary(wire::encode(&request).unwrap())).await.unwrap();
    socket
}

/// Reads controls while explicitly answering hop-local WebSocket heartbeats.
async fn response(socket: &mut Socket) -> Response {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await.unwrap().unwrap() {
                Message::Binary(bytes) => {
                    assert_eq!(u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize, bytes.len() - 4);
                    return serde_json::from_slice(&bytes[4..]).unwrap();
                }
                Message::Ping(bytes) => socket.send(Message::Pong(bytes)).await.unwrap(),
                other => panic!("Unexpected relay message: {other:?}"),
            }
        }
    }).await.unwrap()
}

/// Requests a lease in the test group's directory.
fn listen(secret: &str, token: &str) -> Request {
    Request::Listen { version: wire::VERSION, group: wire::digest("discovery-group", "家"),
        token: token.into(), receiver: secret.into(), identity: None }
}

/// Addresses the matching test receiver without publishing its private key.
fn dial(secret: &str) -> Request {
    Request::Dial { version: wire::VERSION, group: wire::digest("discovery-group", "家"),
        token: TOKEN.into(), endpoint: wire::digest("receiver", secret) }
}

/// Redeems a test ticket using the device credential, never the admin credential.
fn accept(ticket: String) -> Request {
    Request::Accept { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), ticket }
}

/// Verifies a bounded, byte-exact relay transfer.
async fn transfer(sender: &mut Socket, peer: &mut Socket, payload: Vec<u8>) {
    sender.send(Message::Binary(payload.clone())).await.unwrap();
    let received = tokio::time::timeout(Duration::from_secs(3), peer.next()).await.unwrap().unwrap().unwrap();
    assert_eq!(received, Message::Binary(payload));
}

/// Registers one test receiver using an independent deployment key.
async fn receiver(url: &str, secret: &str) -> Socket {
    let mut socket = request(url, listen(secret, TOKEN)).await;
    assert!(matches!(response(&mut socket).await, Response::Listening));
    socket
}

/// Builds a data pipe from two outbound connections and one receiver notification.
async fn pipe(url: &str, listener: &mut Socket, secret: &str) -> (Socket, Socket, String) {
    let mut dialing = request(url, dial(secret)).await;
    let Response::Incoming { ticket } = response(listener).await else {
        panic!("Missing connection ticket")
    };
    let mut accepting = request(url, accept(ticket.clone())).await;
    assert!(matches!(response(&mut accepting).await, Response::Ready));
    assert!(matches!(response(&mut dialing).await, Response::Ready));
    (dialing, accepting, ticket)
}

/// Checks large bidirectional opaque payloads and one-use accept capabilities.
#[tokio::test]
async fn opaque_data_is_bidirectional_and_accept_ticket_is_single_use() {
    let server = server().await;
    let secret = wire::digest("test", "receiver");
    let mut listener = receiver(&server.url, &secret).await;
    let (mut left, mut right, ticket) = pipe(&server.url, &mut listener, &secret).await;
    transfer(&mut left, &mut right, vec![0xa5; 1024 * 1024]).await;
    transfer(&mut right, &mut left, vec![0, 255, 1, 128]).await;
    let mut replay = request(&server.url, accept(ticket)).await;
    assert!(matches!(response(&mut replay).await, Response::Error { code } if code == "TICKET_EXPIRED"));
}

/// Rejects unauthorized registration and lets the authenticated owner renew a stale control lease.
#[tokio::test]
async fn deployment_authentication_and_receiver_ownership_are_enforced() {
    let server = server().await;
    let secret = wire::digest("test", "receiver");
    let mut denied = request(&server.url, listen(&secret, "wrong")).await;
    assert!(matches!(response(&mut denied).await, Response::Error { code } if code == "REGISTRATION_DENIED"));
    let _previous = receiver(&server.url, &secret).await;
    let mut listener = receiver(&server.url, &secret).await;
    let _ = pipe(&server.url, &mut listener, &secret).await;
}

/// Requires the shared token and returns only live public device coordinates.
#[tokio::test]
async fn token_scoped_discovery_tracks_online_devices_without_revealing_receiver_keys() {
    let server = server().await;
    let secret = wire::digest("test", "discoverable");
    let mut listener = request(&server.url, Request::Listen {
        version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), receiver: secret.clone(),
        identity: Some(wire::DeviceIdentity { nodeId: "computer".into(), displayName: "My computer".into() }),
    }).await;
    assert!(matches!(response(&mut listener).await, Response::Listening));
    let mut denied = request(&server.url, Request::Discover { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: "wrong".into() }).await;
    assert!(matches!(response(&mut denied).await, Response::Error { code } if code == "REGISTRATION_DENIED"));
    let mut query = request(&server.url, Request::Discover { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into() }).await;
    let Response::Device { device } = response(&mut query).await else { panic!("Missing live device") };
    assert_eq!(device.identity.nodeId, "computer");
    assert_eq!(device.identity.displayName, "My computer");
    assert_eq!(device.endpoint, wire::digest("receiver", &secret));
    assert_ne!(device.endpoint, secret);
    assert!(matches!(response(&mut query).await, Response::Discovered));
    listener.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let mut query = request(&server.url, Request::Discover { version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into() }).await;
            if matches!(response(&mut query).await, Response::Discovered) { break; }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
}

/// Ends an affected data pipe without disrupting an independent device connection.
#[tokio::test]
async fn closing_one_pipe_does_not_close_another_pipe() {
    let server = server().await;
    let secret = wire::digest("test", "receiver");
    let mut listener = receiver(&server.url, &secret).await;
    let (mut left, mut right, _) = pipe(&server.url, &mut listener, &secret).await;
    let (mut other_left, mut other_right, _) = pipe(&server.url, &mut listener, &secret).await;
    left.close(None).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(3), right.next())
        .await
        .unwrap();
    assert!(matches!(
        closed,
        None | Some(Ok(Message::Close(_))) | Some(Err(_))
    ));
    transfer(&mut other_left, &mut other_right, vec![42]).await;
}

/// Rejects malformed protocol versions and invalid frame lengths before registration.
#[tokio::test]
async fn malformed_preludes_and_unknown_versions_are_rejected() {
    let server = server().await;
    let mut unknown = request(
        &server.url,
        Request::Discover {
            version: 99,
            group: wire::digest("discovery-group", "家"),
            token: TOKEN.into(),
        },
    )
    .await;
    assert!(
        matches!(response(&mut unknown).await, Response::Error { code } if code == "INVALID_REQUEST")
    );
    let (mut socket, _) = connect_async(&server.url).await.unwrap();
    socket
        .send(Message::Binary(vec![255, 255, 255, 255, 0]))
        .await
        .unwrap();
    assert!(
        matches!(response(&mut socket).await, Response::Error { code } if code == "INVALID_REQUEST")
    );
}

/// Established binary streams terminate on invalid data without injecting a control response.
#[tokio::test]
async fn established_stream_errors_do_not_become_business_bytes() {
    let server = server().await;
    let secret = wire::digest("test", "receiver");
    let mut listener = receiver(&server.url, &secret).await;
    let (mut left, mut right, _) = pipe(&server.url, &mut listener, &secret).await;
    left.send(Message::Text("invalid data type".into())).await.unwrap();
    for socket in [&mut left, &mut right] {
        let message = tokio::time::timeout(Duration::from_secs(3), socket.next()).await.unwrap();
        assert!(matches!(message, None | Some(Ok(Message::Close(_))) | Some(Err(_))));
    }
}

/// Refuses unbounded metadata before placing a device in the discovery directory.
#[tokio::test]
async fn invalid_device_metadata_is_rejected() {
    let server = server().await;
    for node in ["", "bad/node"] {
        let mut socket = request(&server.url, Request::Listen {
            version: wire::VERSION, group: wire::digest("discovery-group", "家"), token: TOKEN.into(), receiver: wire::digest("test", node),
            identity: Some(wire::DeviceIdentity { nodeId: node.into(), displayName: "Device".into() }),
        }).await;
        assert!(matches!(response(&mut socket).await, Response::Error { code } if code == "INVALID_DEVICE"));
    }
}
