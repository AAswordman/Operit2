# Device Space automatic connections

Pairing is a persisted, operator-confirmed trust relationship between two devices.
A connection is one authenticated, live Link carrier. An admitted Space can create
connections without creating pairing records. Admission and business capabilities
remain owned by the replayed network-control policy.

## Ownership

- `PeerStateStore` owns manual pairing credentials and listener configuration.
- `HostRuntimePeerService` owns authentication, the single channel per peer, and
  total connection capacity. Both pairing and Space connections use its existing
  handshake, encrypted framing, heartbeat, Call/Watch/Push dispatcher and Host I/O.
- `peer/mesh.rs` owns candidate selection, probe backoff, connection budgets and
  idle-edge replacement. `peer/mesh/authority.rs` owns volatile Space grants;
  `peer/mesh/topology.rs` owns adjacency, measurements and topology exchange.
- `PeerRouter` supplies admitted, reachable candidates and routes negotiation
  Calls. It does not open sockets or write pairing records.
- Persistence synchronization uses authenticated Space channels. It does not own
  connection selection, topology publication or transport lifetimes.
- Flutter consumes `deviceSpaceSnapshotFlow`; it does not probe devices or infer
  connections from membership.

## Negotiation

The caller requests `node.space.connections::offer` along an existing admitted
Space route. The receiver checks membership, reserves one automatic slot and
returns a random 256-bit capability plus active listener addresses. The grant is
bound to the caller, receiver and current Space, expires after 30 seconds before
use, and is consumed once after authenticated possession is proved.

The caller reserves total and automatic capacity before negotiation, then uses
the existing ephemeral-key handshake with purpose `space`. Neither endpoint
writes an inbound/outbound pairing credential. Established grants are volatile;
every inbound operation rechecks the exact grant and current Space admission.
The maintenance worker closes grants after Space changes or policy revocation.

The offer follows the existing graph's hop-by-hop trust model. Network addresses
are dial hints; identity and capability proof determine whether a carrier is
accepted. Existing pairing secrets are never distributed to Space members.
Neighbors also announce successful dial coordinates without credentials. This
lets other members try public listener coordinates already used by a bridge,
including servers whose own interface list contains only private addresses.

## Address discovery and reachability

For an existing `A-B-C` route, A requests C's offer through B. C reads its actual
bound listeners and ports. Wildcard listeners are expanded using the Host's
interface addresses; private addresses are still useful candidates within a LAN.
Configured relay coordinates are included separately. No interface address is
assumed to be a public NAT mapping.

A combines its discovery records, neighbors' successful coordinates for C and
C's offer. Shared TCP coordinates carry an explicit `tcp://` scheme, including
when their original manual pairing stored a bare socket address. URLs carrying
credentials, queries or fragments are not exported as neighbor hints.

At present, the existing discovery helper lists configured relay coordinates
before LAN discovery records. Endpoint attempts are sequential and stop at the
first authenticated carrier, with at most 32 candidates and a 30-second overall
negotiation deadline. This is not a race for the fastest endpoint and the budget
does not guarantee that every candidate is attempted. It neither scans subnets
nor treats an ICMP response or a neighbor's success as proof of reachability.
Only an opened carrier followed by target identity and capability verification
creates an automatic edge.

NAT traversal belongs to the existing relay transport and Host ICE API. When
both endpoints and the configured rendezvous support it, that transport exchanges
ICE descriptions, uses its configured STUN service and checks a direct data
channel. This mesh change does not implement another NAT traversal stack.
Consequently, an automatic graph edge represents an authenticated logical Link;
its transport can use ICE or a relay. The topology currently exposes the Link
adjacency, provenance and RTT, not the selected physical ICE candidate pair.

The existing `PeerTransport` contract contains six carriers: HTTP, WebSocket,
TCP, serial, Bluetooth Classic and relay. This change automatically acquires
network candidates for HTTP, WebSocket, TCP and configured relay services. Each
uses its own Host adapter and the same runtime identity/capability handshake.
HTTPS and WSS retain the explicit URL's TLS behavior.

Serial and Bluetooth Classic pairings and connections continue to use the shared
Link lifecycle and participate in the Space graph. They are not automatically
discovered by the new mesh worker: a serial port name belongs to the dialing
Host, and Bluetooth requires local proximity, permission and service discovery.
A neighbor's serial port name or Bluetooth address is not sufficient evidence
that another member can open that carrier. No local peripheral is opened merely
because a remote Space member advertised it.

## Budgets and optimization

The default limits are 32 total connections and 4 automatic connections per node,
with at most 4 concurrent background connection attempts shared with pairing
reconnection. Constrained endpoints use 2 total, 1 automatic and 1 attempt.
Pending receiver grants also consume automatic capacity. Semaphores reserve
capacity before work starts; cancellation releases uncommitted reservations.

Manual pairing reconnections are scheduled before automatic attempts. Candidates
come from reachable, active Space members; manual pairing peers are maintained by
their existing lifecycle. The worker explores untried members and longer routes,
then revisits older candidates. Failed attempts back off from 60 to 300 seconds.
A stable node-ID order gives one side the first attempt and resolves simultaneous
negotiation without opening duplicate persistent carriers.

For budgets larger than one, one automatic slot supports exploration. After two
minutes, an idle automatic edge with the worst measured RTT can be retired when a
route still exists without it. Calls, Watches, Pushes and recent business traffic
prevent retirement. Manual pairing peers are not selected for this replacement.
This is bounded topology exploration, not a requirement to keep a complete mesh.

Heartbeat RTT measurements feed the existing route-cost calculation. Unmeasured
connections remain unmeasured until a heartbeat supplies a sample. There is no
new bandwidth or packet-loss estimator in this change.

## Live topology

The connection owner publishes adjacency and connection provenance, and exchanges
topology independently of file replication. Leased topology publications do not
append business synchronization operations or advance durable business clocks.
The worker ticks every 3 seconds;
connection changes invalidate the next publication immediately. Imported changes
are forwarded on the next maintenance tick without rewriting local measurements. Stable topology
and RTT announcements refresh every 15 seconds with a 45-second lease. Remote
topology propagation is eventual, while local connecting/connected/disconnected
state is pushed through the existing peer-change subscription.

The device-space screen opens in topology mode. It distinguishes manual and
automatic connections, shows attempts separately from live connections, and
shows measured local RTT in connection details. Remote edges remain identified
as owner announcements rather than locally observed live channels.

Wire compatibility advances to Peer protocol 41. All participating Core and Edge
endpoints must use the same protocol version.

Explicitly disconnecting an automatic edge or removing a manual pairing records
a node-local, Space-scoped automatic-edge block. The group membership is retained;
other members may still route traffic to that device. A new explicit pairing
clears the local block. Policy isolation continues to use the shared policy rather
than this local connection preference.
