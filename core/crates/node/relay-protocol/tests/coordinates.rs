use operit_relay_protocol::*;

/// Keeps relay endpoints distinct from direct peers and validates public service coordinates.
#[test]
fn typed_coordinates_round_trip_without_accepting_credentials_or_redirects() {
    let id = digest("receiver", "private-receiver-key");
    for origin in [
        "192.0.2.1:37197",
        "wss://relay.example",
        "ws://[2001:db8::1]:37197",
    ] {
        let normalized = server_url(origin).unwrap();
        let address = endpoint(origin, &id).unwrap();
        assert_eq!(parse_endpoint(&address).unwrap(), (normalized, id.clone()));
    }
    for origin in [
        "https://relay.example",
        "wss://user:password@relay.example",
        "ws://relay.example/path",
        "wss://relay.example?token=secret",
        "ws://relay.example/#fragment",
        "ws://relay.example:0",
    ] {
        assert!(server_url(origin).is_err(), "{origin}");
    }
    assert!(parse_endpoint("wss://relay.example").is_err());
    assert_ne!(
        digest("invitation", "private-code"),
        digest("receiver", "private-code")
    );
}

/// Keeps short user-selected Unicode groups independent of deployment authorization.
#[test]
fn discovery_groups_accept_user_values_and_do_not_reuse_the_server_credential() {
    let mut config = RelayConfig { server: "wss://relay.example".into(), accessToken: "server-secret".into(),
        receiverKey: "receiver-secret".into(), discoveryToken: "家".into() };
    let first = config.group().unwrap();
    assert!(valid_id(&first));
    config.accessToken = "other-server-secret".into();
    assert_eq!(config.group().unwrap(), first);
    config.discoveryToken = " 家".into();
    assert_ne!(config.group().unwrap(), first);
    for invalid in ["".into(), "a".repeat(257)] {
        config.discoveryToken = invalid;
        assert!(config.group().is_err());
    }
}
