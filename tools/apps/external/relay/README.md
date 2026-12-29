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

`GET /healthz` returns `ok`. The versioned WebSocket endpoint is `/operit/relay/v3`.

### Standalone web console

1. Generate an independent 32-byte random key as 64 lowercase hex digits (`openssl rand -hex 32`). Do **not** reuse or distribute the device token.
2. Set `OPERIT_RELAY_ADMIN_TOKEN` in `/etc/operit-relay.env`, Windows `relay.env`, or the foreground process environment. Restart the relay. Without this setting the console is disabled. Do not combine it with enterprise `OPERIT_RELAY_GRANTS`.
3. Set `OPERIT_RELAY_ADMIN_BIND=127.0.0.1:37199` to serve the console on a private loopback-only listener. Restart the service after making both changes. Use `ssh -N -L 127.0.0.1:37199:127.0.0.1:37199 user@server` and open `http://127.0.0.1:37199/admin`. For existing installations that omit the admin bind, admin routes still share the relay listener. In that mode restrict both `/admin` and `/admin/*` to operators behind HTTPS and keep the upstream private.

The binary embeds all assets. Authentication stays in page memory until logout or reload.
Pause rejects new registrations and dials. Discovery, outstanding tickets and existing pipes continue to work. Restarting reopens admission.

The dashboard polls authenticated `GET /admin/details` every ten seconds. The original
`/admin/status` aggregate response is unchanged. Operators see discovery hashes, advertised
device names and node IDs, TCP peers, session timestamps, modes, typed errors and traffic.
Behind a proxy the address is the immediate peer. No forwarded headers are trusted.
The relay has no plaintext discovery names. ICE indicates negotiation, not a confirmed direct connection.

Only successfully forwarded WebSocket binary payloads count, once per delivery, including
negotiation bytes. Counters exclude transport overhead, heartbeat, STUN and direct traffic.
History is process-local: ten minutes of samples, 500 events and completed totals for
the 256 most recently closed groups. Global totals survive group eviction. Restart clears all history.
Events exclude access keys, receiver secrets, tickets and message bodies. When embedding
the router, serve with `into_make_service_with_connect_info::<std::net::SocketAddr>()`
for peer addresses and run `sample_traffic()` once for the traffic chart.

### Server access and user-selected discovery groups

Give authorized users **one server access token**, `OPERIT_RELAY_TOKEN`, for registration, discovery, dialing and accepting tickets. It does not grant administration. Remove the retired `OPERIT_RELAY_TOKENS` setting when upgrading.

Set up **Connection settings → Relay** on one trusted device:

- Relay address: the deployment's reachable WS(S) origin.
- Server access token: provided by the deployment operator; saved privately.
- Discovery group token: any user-chosen nonempty value, up to 256 UTF-8 bytes.

On another device, use Operit's **Add device → Scan code** and confirm the trusted device.
With WSS and an enrollment-capable relay, the scanner can reach the showing device even before
it has any relay settings. After the normal Operit pairing succeeds, it saves the relay group
and its own receiver key automatically. Existing paired devices that are active in the same
Space also enroll over their authenticated link when a peer already has relay access. A
disconnected device with no working path can scan a freshly generated code from the configured
device, which renews that pairing. Existing relay configurations for a different group are
protected from replacement.

Clients send the SHA-256 group identifier, and the relay checks scoped credentials using
HMAC-SHA-256. The QR grant only dials its specified receiver for up to five minutes.
The group-scoped credential is delivered on the authenticated pairing channel. The
deployment access token and receiver keys stay on their own devices. Group access
confers relay connectivity. Operit independently checks the pairing and Space policy
for application traffic. The settings API restores the editable group value, and a
blank access field preserves the saved credential for the same server.

Registration creates a group until its last receiver leaves; queries allocate none. Up to 256 live groups share process socket and bandwidth budgets. Device IDs, receiver ownership, addresses and one-use tickets are isolated per group.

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

Save the same three settings on both devices, then choose either method:

- **Add device** lists online group members alongside LAN devices. Select the target, enter its displayed code and request Space approval.
- **Show connection QR** on the receiver, scan on the other device and confirm the target Space without a code. Administrator permissions determine automatic approval. Invitations expire in five minutes, are consumed on success and are replaced on refresh.

Clearing the saved relay address disables discovery and reception. Switching both devices to the same new relay and group does not require pairing again: discovery can repair the route after verifying saved credentials.

## Automatic connection selection

Upgrade service and clients together to v3 and configure a discovery group. Every control request requires both server authorization and an explicit group. Direct v2 QR behavior is unchanged.

Both pairing methods negotiate the same paths on desktop, Android, iOS, OpenHarmony and browser Hosts:

- With ICE on both ends, the service forwards bounded offers and answers. Devices test local IPv4/IPv6 and STUN candidates concurrently. A reliable ordered SCTP/DTLS DataChannel carries the encrypted Link directly; the relay only handles rendezvous.
- Without ICE or when direct setup fails (including blocked UDP or restrictive NAT), v3 peers use the WebSocket relay without extra pairing steps. Keep TCP reachable. The service does not install router mappings or predict symmetric NAT ports. Actual direct connection rates depend on the network.

`PeerConnection::usesRelay()` and `PeerPath` logs identify the active carrier; the saved rendezvous transport stays `relay`.
When both peers advertise live ICE upgrades, a relayed Link retries direct connectivity
in the background. The receiver starts the reverse round immediately. Subsequent
rounds alternate initiators, waiting 5 seconds and then tripling the delay up to 3 minutes. Only the deployment's STUN addresses are used.
Native peers start with dual-stack ICE, then try each side's shared IPv4 port
against the other side's dual-stack candidates, then shared ports on both sides.
The shared-port strategy compares mappings from up to four distinct UDP STUN targets
in parallel. Targets are grouped by OS-selected source address. Only mappings
from the chosen ICE socket are advertised. Configure independent STUN addresses in
`OPERIT_RELAY_STUN_URLS` to compare mappings; one address alone cannot show whether
the mapping changes by destination. On a private IPv4 route the native client also
requests a temporary UDP lease through PCP, NAT-PMP or UPnP if the gateway supports
it. This exposes only the dedicated ICE socket. The client requests removal on drop;
if removal fails, the lease can remain until it expires. The relay needs no update.
The relay keeps carrying Link traffic during checks. Before switching, both peers
verify the direct channel and drain ordered relay frames through a barrier. No call
is replayed. Older peers keep their initial path. The relay dashboard records the
initial decision; a later upgrade closes the data sockets, not the listener.

After a connection failure, LAN and relay discovery match the paired node ID and Core renegotiates the connection, saving new coordinates only after authentication. Space membership stays unchanged. Losing a live channel wakes discovery and reconnection immediately. Periodic discovery runs every 15 seconds and disconnected peers are checked every 3 seconds. Up to three endpoints can open concurrently, with a 250 ms head start for LAN over relay. Authentication stays serial.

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
- SDP is bounded to 64 KiB per signal. Initial gathering has a 1.5 second Host
  window. After answer exchange, peers supporting live upgrades allow 750 ms per
  side for fast direct setup; older peers retain the 4 second offerer budget. Background retries
  allow 5.1 seconds for native gathering and 12 seconds for direct checks. Data channels use reliable ordered 16 KiB chunks with bounded queues
  and output backpressure. The STUN responder retains no client state and caps
  valid responses at 1,000 per second for the process.
- Closing a one-shot direct pairing channel waits up to two seconds for queued
  SCTP output to drain before releasing DTLS/ICE sockets, so the final reply is
  not lost by an immediate close.

Local real-socket tests verify direct transport and relay
selection; deployment-specific Internet success rates require real network testing.
