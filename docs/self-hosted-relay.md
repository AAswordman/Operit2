# Self-hosted device relay

The relay is a transport service for two paired devices. It is not a CoreNode,
does not join a Space, and cannot dispatch tools or read business messages.

## Source ownership

| Layer | Location | Responsibility |
| --- | --- | --- |
| Standalone service | `tools/apps/external/relay` | Registration leases, token-authenticated device directory, connection tickets, STUN binding responses, opaque signaling/forwarding, deployment |
| Minimal wire crate | `core/crates/node/relay-protocol` | Versioned control messages and relay coordinate validation |
| Core transport | `core/crates/node/peer-link/src/transport/relay.rs` | Host WebSocket dialing, outbound receiving, control reconnection |
| Connection selection | `core/crates/node/peer-link/src/transport/relay_path.rs` | Bounded ICE negotiation, two-party direct/relay selection before Link framing |
| Host capability | `core/crates/foundation/host-contract/src/Ice.rs` | ICE session and reliable ordered stream contract |
| Native / browser Host providers | `hosts/common/operit-host-native-ice`, `hosts/web/src/ice.rs` | ICE/STUN, DTLS/SCTP, socket ownership, gathering, buffer backpressure |
| Core pairing | `core/crates/node/runtime` | Private receiver configuration, invitation creation, existing PAKE/session engine |
| Flutter | Connection settings, device list, QR dialog | One-time setup, discovery, ordinary code pairing, QR Space admission |

The CLI uses the same Core transport and restores a saved receiver, including
when there are no local listeners. The relay executable is independently
deployable; it is not an AI tool package and does not start the full CLI runtime.
Native deployment is the supported setup: run the executable directly, install
the Linux systemd unit through `tools/apps/external/relay/install.sh`, or use the Windows
foreground launcher `tools/apps/external/relay/start.ps1`. Server access tokens are created once
by the installers/launchers and retained across restarts. No container runtime is
required. Prebuilt release publication is a separate distribution step.

## Connection lifecycle

1. Receiver opens a control WebSocket and sends `listen(version, token, group, receiver, identity)`.
   The deployment token authorizes registration; the receiver key identifies its
   owner. An authenticated renewal replaces that owner's old control lease.
2. A dialer connects to `relay+ws[s]://origin/<receiver-hash>`. It opens an ordinary
   Host WebSocket to `/operit/relay/v3` and sends `dial(version, token, group, endpoint)`.
   The server token authorizes use; the user-selected group scopes receiver lookup.
3. The service sends `incoming(ticket)` to the receiver. The receiver opens a
   separate outbound socket with `accept(version, token, group, ticket)`. Tickets are one-use,
   belong to the receiving group and time out after 15 seconds. A foreign group
   cannot consume or invalidate another group's ticket.
4. Updated ICE-capable endpoints send `dialIce`/`acceptIce`. If both opt in, they
   receive `negotiate(stunServers)` and exchange opaque bounded SDP messages over
   their pipe. ICE gathers LAN/IPv6 and STUN-reflexive candidates, then checks
   direct reachability. A caller sends `select(direct)`, and the receiver sends
   `selected(direct)` after checking its own channel readiness. Both choose the
   same carrier before any Link authentication bytes are emitted.
   Direct selection includes a two-way data-channel confirmation before either
   endpoint releases its rendezvous socket.
5. A ready direct channel carries Link bytes over reliable ordered SCTP/DTLS;
   otherwise the acknowledged WebSocket relay carries those bytes. Relay-only or
   mixed ICE-capability endpoints receive `ready` and begin relay Link framing
   immediately. Authentication failures are terminal, not reasons to change paths.

The ordinary pairing lifecycle makes separate connections for start,
confirmation, and the saved-credential session. The relay supports all three;
registration does not grant authorization and does not create a reverse pairing.
Shared Core code uses Host network and scheduler interfaces, including deadlines.
Only Host providers and the standalone service own platform networking/timers.
Cancellation releases candidate sessions; selected paths remain fixed for the
connection. Subsequent credential reconnections repeat selection from the saved
relay coordinate. Calls are not replayed and streams are not migrated.

## One configuration and one pairing flow

Each device saves the relay address, server access token and user-selected discovery token in **Connection settings →
Relay**. This is the only application entry point for these settings. A device
opens its own outbound receiver lease and publishes only its node ID, display
name and public relay handle. `discover(version, token, group)` returns live candidates
one bounded `device` response at a time, followed by `discovered`. The directory
requires the configured server access token and a valid group digest, and excludes
receivers without display metadata. The deployment configures one
`OPERIT_RELAY_TOKEN`; there is no preconfigured list of user groups. Any nonempty
user discovery token of at most 256 UTF-8 bytes selects a namespace through
`digest("discovery-group", value)`. The original discovery text is stored locally.
All registration, discovery, ordinary/ICE dialing and ticket acceptance require
server access plus the group. Identical receiver keys or node IDs across groups
cannot replace each other's registrations. A foreign ticket cannot be consumed
or invalidated across groups. Short discovery values are allowed and guessable;
matching one still grants no pairing or Space authorization.

The registry creates a group only for a live registration, bounds live groups to
256, and removes empty groups. Discovery queries do not allocate entries.
`OPERIT_RELAY_TOKENS` is retired and startup rejects it explicitly. The runtime
passes saved credentials only to the configured server origin. Neither token is
included in QR or device coordinates. Protocol v3 requires clients and services
to update together; old settings retain the server credential but require an
explicitly chosen discovery token before receiving or discovering. Group
namespaces do not provide independent process, socket or bandwidth budgets.

Core merges LAN and relay candidates by node ID, excludes itself and already
paired devices from **Add device**, and uses the configured relay coordinate for devices registered
there so ICE selection works across both local and remote networks. Both discovery
sources run concurrently. The relay query is bounded by the discovery deadline;
a configured relay failure is reported rather than replaced by a stale relay list.
A Host without LAN discovery can still discover devices through its relay.

Already paired identities remain in the internal route candidates. The existing
background discovery worker refreshes the relay directory as well as LAN and
directory announcements, including when no LAN discovery Host is installed.
Relay snapshots have a 30-second monotonic lease, are scoped to the exact server,
server access token, discovery token and receiver key, and are replaced by complete live results. Changing that
configuration invalidates old hints. The worker refreshes remote sources at most
once every 15 seconds and attempts disconnected peers on its existing 3-second
tick; transport and authentication deadlines still apply.

A healthy authenticated channel remains in use. After disconnection, the saved
pairing's node ID selects discovered coordinates across LAN and relay transports.
The existing session handshake must prove the stored device identity and secret
before Core saves the new address and transport. The session ID and secret remain
unchanged; the receiver shows no new pairing prompt. The same mechanism supports
LAN-to-relay and relay-to-LAN reconnection. An advertisement alone cannot rewrite
credentials, restore a removed pairing or overwrite a concurrent operator edit.
Changing networks does not replay active calls or migrate existing streams.

The user selects a device in **Add device**. That runs the existing `startPairing`
operation, displays the ordinary six-digit confirmation code on the receiving
device, and asks the initiating device to enter it. The existing `finishPairing`
operation verifies the code. The discovery group grants discovery only: this flow grants
neither automatic pairing nor Space membership. Existing Space approval and
permissions apply after manual pairing.

QR is the existing shortcut for pairing and Space admission, independent of the
transport. A five-minute, single-use invitation carries a random 32-byte PAKE
secret and the receiving device's coordinates, and binds its consent to the
current Space. Both direct v2 and relay v3 invitations use the same device
confirmation screen. After confirmation, Core runs the existing authenticated
pairing and Space admission flow, including the existing administrator check for
automatic approval. Neither QR screen asks for another relay address or token.
There is no separate relay pairing form, twelve-character invitation code,
public invitation locator, or relay-specific pairing API.

`RuntimeRemoteLinkService` exposes `configureRelay(server, accessToken, discoveryToken)`,
`relayServer`, `relayDiscoveryToken`, and the existing
`discoverPeers`, `startPairing`, `finishPairing`, `peerConnectionCode`,
`inspectPeerConnectionCode`, and `startPairingFromCode`. V2 remains the direct
listener format and v3 carries a relay coordinate. Private relay preferences
remain node-local and are excluded from Space synchronization. The app never
exports the saved token through its public facade.

## Scope and verification

This implementation provides ICE/STUN direct connectivity with an agreed relay
path when direct connectivity fails. This does not guarantee a particular direct
connection percentage: restrictive NATs/firewalls and UDP blocking still require
relay forwarding. Both devices must reach the deployment for rendezvous. Runtime
limits and the absence of a persistent/shared server registry are documented in
the [deployment guide](../tools/apps/external/relay/README.md).

Server tests exercise real sockets, authorization, live discovery metadata, one-use
tickets, large bidirectional payloads, malformed inputs, and connection isolation.
Core tests exercise real ICE direct transfer, direct setup failure, mixed Host
capabilities, bounded selection, and end-to-end pairing over a loopback relay.
Route-correction tests cover background LAN-to-relay and relay-to-LAN
reconnection, preserving healthy channels and saved credentials, rejecting a
same-node impostor with the wrong secret, and invalidating old directory hints.
Flutter tests cover the unified discovery/code flow, single-location settings,
and identical QR confirmation for direct and relay coordinates. These local checks do not establish real Internet/device behavior.
