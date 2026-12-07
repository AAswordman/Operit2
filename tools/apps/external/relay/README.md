# Operit self-hosted relay

This is an independent rendezvous, STUN and WebSocket byte relay. It has no CoreNode identity, Space
membership, business dispatcher, or device pairing credentials. Both devices make
outbound connections; the receiving device needs no public listening port.

## Native deployment

The relay runs as a standalone executable. It needs no container runtime,
database, discovery service, or Operit application. Deploy it on a machine that
both devices can reach: an existing computer, NAS, or server. Purchasing a server
is optional. A machine behind NAT needs reachable mappings for TCP and UDP port 37197.
TCP provides rendezvous and relay data; UDP provides STUN address discovery.

Build the native executable on a development machine for the deployment OS and
CPU architecture:

```text
cargo build --release --locked --manifest-path tools/apps/external/relay/Cargo.toml
```

The output is `tools/apps/external/relay/target/release/operit-relay` on Linux/macOS and
`tools/apps/external/relay/target/release/operit-relay.exe` on Windows. Copy the executable and
the relevant files from `tools/apps/external/relay` to the deployment machine. Rust and the
repository sources are needed for building; running an already built executable
does not require Rust. A binary must match the target system's architecture and
runtime libraries.

Versioned deployment archives are created with the project Python environment:

```text
python tools/build_scripts/build_relay.py
```

Run this on Windows x86_64 or Linux x86_64. Linux requires the Rust target
`x86_64-unknown-linux-musl` and produces a static binary. Archives are staged as
`tools/release/dist/operit2-relay-<platform>-x86_64-<release-version>.zip` (Windows)
or `.tar.gz` (Linux), using the shared App/CLI release version. Extract the archive
and follow `START-HERE.txt`; deployment requires no Rust installation. Each archive
includes the executable, platform deployment scripts, documentation and a build
manifest. Private server credentials are generated at deployment and are never packaged.

### Linux: install as a systemd service

```sh
sudo sh tools/apps/external/relay/install.sh ./operit-relay
```

Keep `install.sh` and `operit-relay.service` in the same directory. The installer
copies the binary to `/usr/local/bin/operit-relay`, creates a private random
server access token in `/etc/operit-relay.env`, and starts/enables the systemd
service. Reinstalling preserves that configuration and key. This mode requires a
Linux distribution running systemd. Open TCP 37197 in the host firewall and the
provider's security group, and open UDP 37197 for direct connection discovery.

```sh
sudo cat /etc/operit-relay.env       # read the address and server access token
systemctl status operit-relay       # inspect service status
journalctl -u operit-relay -f        # follow logs
sudo systemctl restart operit-relay # apply edited environment settings
sudo systemctl disable --now operit-relay # stop and disable autostart
```

### Windows: run directly

```powershell
.\tools\apps\external\relay\start.ps1 -Binary .\operit-relay.exe
```

The launcher creates `tools/apps/external/relay/relay.env` with a private random server access
token on the first run and reuses it on later starts. Read `OPERIT_RELAY_TOKEN`
from that file when configuring each device. Keep the launcher window
open; Ctrl+C stops it. Allow the chosen inbound TCP and UDP ports in Windows Firewall.
Edit `relay.env` to change its binding, or pass `-BindAddress '127.0.0.1:37197'`
when first creating it. `-Config` accepts another configuration file location.
This launcher is a foreground process, not a Windows Service.

### Linux/macOS: run in the foreground

```sh
export OPERIT_RELAY_BIND=0.0.0.0:37197
export OPERIT_RELAY_TOKEN="$(openssl rand -hex 32)"
./operit-relay
```

Keep the key in your private process/service configuration for later runs.
`OPERIT_RELAY_TOKEN` is the server access credential and must contain 24–256 bytes.
No key is hard-coded. Users choose their discovery tokens on devices, not in this file. The default
binding is `0.0.0.0:37197`. The executable also accepts `OPERIT_RELAY_STUN_BIND`
(UDP binding, defaults to the TCP binding) and `OPERIT_RELAY_STUN_URLS`
(comma-separated public `stun:`/`stuns:` URLs, at most four). With no URL override,
devices use the entered rendezvous hostname and port for UDP STUN. The executable consumes these environment
variables; the Windows launcher and systemd service load their environment files.

`GET /healthz` returns `ok`. The versioned WebSocket endpoint is
`/operit/relay/v3`.

### Server access and user-selected discovery groups

The deployment has **one server access token**, configured with
`OPERIT_RELAY_TOKEN`. Give this credential to users permitted to use the service.
It authorizes registration, discovery, dialing and accepting connection tickets.
The service does not preconfigure user groups. `OPERIT_RELAY_TOKENS` is retired;
remove that setting when updating an older multi-token deployment.

Each device has three fields in **Connection settings → Relay**:

- Relay address: the deployment's reachable WS(S) origin.
- Server access token: provided by the deployment operator; saved privately.
- Discovery group token: any user-chosen nonempty value, up to 256 UTF-8 bytes.
  Enter exactly the same value on devices that should discover each other.

For example, two devices can use `home` or `家里` as their discovery group without
asking the operator to register it or restart the service. A different value is
an independent device and ticket namespace. Short values are allowed; anyone
with server access who chooses the same value joins the same discovery group.
This is discovery isolation, while device pairing and Space permissions provide
access to business operations.

The client sends a domain-separated SHA-256 group identifier instead of the
original discovery text. An address or QR contains neither token. Both devices
must already have the same server access and discovery group settings before
pairing through this relay. The saved access credential is not returned by the
settings API; leaving its field blank preserves it for the same server. The
editable discovery token is restored when reopening settings.

Groups are created by live receiver registration and removed after their last
receiver leaves. Queries do not allocate groups. At most 256 groups can be live
at once; there is no server-maintained token list. Device IDs, receiver ownership
and one-use tickets are independent across groups. Knowing a foreign receiver
address or ticket does not allow access from a different group. Group namespaces
share process socket and bandwidth budgets.

### WSS with a domain

For an Internet deployment, put the relay behind a TLS reverse proxy and use
`wss://relay.example.com`. For example, a Caddy virtual host can contain:

```caddyfile
relay.example.com {
    reverse_proxy 127.0.0.1:37197
}
```

Bind the native service to `127.0.0.1:37197` in that setup. Caddy must run on the same host for that upstream. The
proxy must preserve the WebSocket path and upgrades and permit long connections.
An HTTPS browser client requires WSS. A bare `IP:port` explicitly selects WS;
registration credentials sent over WS have no TLS protection.

For the proxy example, add these settings to the service environment file and
open/forward UDP 37197 directly to the service:

```text
OPERIT_RELAY_STUN_BIND=0.0.0.0:37197
OPERIT_RELAY_STUN_URLS=stun:relay.example.com:37197
```

The TLS reverse proxy forwards WebSockets; it does not forward STUN UDP packets.
The built-in responder speaks plain STUN over UDP. A `stuns:` URL requires a
separate deployment-owned TLS STUN service. No public third-party STUN service
is contacted by default. IPv6 deployments can bind `[::]:37197` and publish an
IPv6-capable hostname; firewall and operating-system dual-stack rules still apply.

## Pair devices

1. On each device, open **Connection settings → Relay** and save the same relay
   address, server access token and a user-chosen discovery group token once. This setting is shared by discovery and transport;
   pairing and QR screens never ask for it again.
2. Open **Add device**. Online devices using that relay and the same discovery group token appear alongside
   LAN devices. Select the target device; its normal pairing-code prompt opens.
3. Enter the code displayed on that device and connect. The existing Space join
   approval applies after ordinary code pairing.

Alternatively, select **Show connection QR** on the receiving device and scan it
on the other device. Confirm the target Space to pair and submit the existing
QR-authorized join request without typing a pairing code. QR simplifies pairing
and Space approval; it adds no relay settings form. Administrator permissions
still determine whether the join can be approved automatically.

QR invitations expire after five minutes and are consumed after successful
pairing. Refreshing the QR replaces the previous invitation. Once paired,
devices use saved device credentials and their relay coordinate; another scan or
code is unnecessary. Clearing the saved relay address disables discovery and
reception through that relay. If both devices move to the same new server, server access token and
discovery group token, background discovery can repair the saved peer coordinate after verifying
the existing device credentials; another pairing is unnecessary.

The server access token permits using the service. The discovery group token
selects which devices can discover and connect to one another. Neither token
creates a device pairing or grants Space membership.

## Automatic connection selection

QR and ordinary device-list pairing use the same connection path. On native desktop,
Android, iOS, OpenHarmony and browser Hosts, both endpoints advertise ICE support
when installed. The service then forwards a bounded offer/answer exchange.
ICE tests local IPv4/IPv6 candidates and STUN-reflexive candidates with simultaneous
connectivity checks. A successful reliable, ordered SCTP/DTLS DataChannel carries
the existing encrypted Link directly between devices. The service remains the
rendezvous point but does not carry that connection's business data.

When gathering or direct connectivity cannot succeed within the bounded setup
window, both devices acknowledge use of the existing WebSocket relay. A device
without an ICE Host also uses this path. This includes networks that block UDP
or NAT/firewall combinations that prevent direct reachability. No extra scan,
code entry, registration key or user choice is required. The relay must remain
reachable over TCP for this guarantee to be useful.

The selected path stays fixed for that authenticated connection. If it fails,
the existing Core connection lifecycle establishes a new authenticated connection
using the paired node ID and current discovered or saved coordinates, and performs
path selection again for relay coordinates. In-flight
calls are not replayed and active streams are not migrated between carriers.
The rendezvous transport name remains `relay` in saved credentials even when its
active data path is direct; `PeerConnection::usesRelay()` and `PeerPath` logs
report the actual carrier. An existing direct v2 QR retains its original behavior.

LAN and relay discovery identify the same device by its node ID. A healthy local
connection remains in use when that device also appears through the relay. When
the connection breaks after leaving the LAN, background discovery and the existing
saved-credential handshake can reconnect through the relay without opening Add
device or entering another code. A newly discovered local address can repair a
saved relay route in the same way. Core saves the new address and transport only
after authentication; the device pairing and Space membership remain unchanged.
The worker queries configured remote discovery every 15 seconds, checks disconnected
peers on its 3-second tick, and uses bounded connection attempts. Network failure
detection and connection setup add latency; this is reconnection, not uninterrupted
stream migration.

Update the service and devices together for protocol v3. Every control request
requires server authorization and an explicit discovery group. Clients from v1/v2
must be upgraded and their user-selected discovery token configured. Relay-only
and ICE-capable v3 clients interoperate. This implementation
does not predict symmetric NAT port allocations, install router mappings, or
claim a measured direct connection rate across Internet providers.

## Operational boundaries

- The service forwards opaque binary messages. SPAKE2 pairing and authenticated
  encryption remain end to end between devices.
- The server sees registered device IDs, display names and public relay handles.
  Only clients with valid server access and the same discovery group can enumerate that directory. It receives
  neither the displayed pairing code nor the QR PAKE secret. QR invitations contain
  private pairing material and should only be shared with the intended person.
- The server access token authorizes receiver registration, discovery, dialing and ticket acceptance; the user group selects their namespace. A private
  receiver key is generated and stored on each receiving device. It is separate
  from device pairing credentials and never included in a QR.
- Each connection uses a separate outbound data socket on each side. One failed
  connection does not terminate another. The receiver renews its control lease
  on the same configured service after connection loss.
- ICE negotiation exchanges network candidates and DTLS fingerprints through the
  service. Those addresses are metadata, not pairing credentials. Direct DTLS
  transport still runs the existing device authentication and encryption.
- Limits: 1,024 sockets per process, 256 receivers and 256 pending connections per group;
  8 KiB control messages and approximately 4 MiB data messages.
  Reads/writes during setup are bounded; control and data sockets have heartbeat
  deadlines. Apply deployment-level connection/rate limits for a shared public
  service. This version has no multi-instance registry or per-user traffic quota.
- Restarting the service removes online registrations and the live directory. Devices
  reconnect and register automatically. QR invitation state remains on the receiving
  device, including its expiry and single-use rules. Existing
  saved device credentials stay on devices.
- SDP is bounded to 64 KiB per signal, candidate gathering has a 1.5 second Host
  window, and direct connectivity has a 4 second Core deadline after answer
  exchange. Data channels use reliable ordered 16 KiB chunks with bounded queues
  and output backpressure. The STUN responder retains no client state and caps
  valid responses at 1,000 per second for the process.
- Closing a one-shot direct pairing channel waits up to two seconds for queued
  SCTP output to drain before releasing DTLS/ICE sockets, so the final reply is
  not lost by an immediate close.

See [the architecture](../../../../docs/self-hosted-relay.md) for source ownership and
the wire lifecycle. Local real-socket tests verify direct transport and relay
selection; deployment-specific Internet success rates require real network testing.
