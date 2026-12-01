# Browser artifact remote compositor stream

The remote Windows WebView artifact now uses browser-produced JPEG compositor
frames over the existing binary Link event transport. The previous live path
called CapturePreview(PNG), decoded the PNG into BGRA on the owner, sent a full
raw pixel array, and uploaded those pixels into another Flutter image. At
1280×720 each raw frame consumed 3,686,400 bytes before transport overhead.
Refreshes were triggered by input/navigation rather than compositor changes.

The new source subscribes to WebView2's `Page.screencastFrame` before invoking
`Page.startScreencast`. JPEG quality is 80, capture is bounded to 1920×1920, and
every second compositor frame is requested. Chromium's default three-frame
screencast acknowledgement window bounds its local outstanding output. This
sampling setting does not promise a fixed frame rate. CDP's local JSON/base64
image is decoded once into compressed bytes on the owner; Link carries binary
JPEG bytes. Page animation can produce output without viewer input.

This applies the remote desktop pipeline's continuous delivery, credits,
decode retirement and visibility ownership to the browser's independent
composition surface. It does not introduce H.264 encoding of that surface or
use the desktop capture target as a substitute for browser content. Browser
JPEG decoding still uses Flutter's image codec and image upload. Native GPU
composition capture and hardware encoding remain separate work.

## Admission and routing

`RuntimeBrowserSurfaceStream` shares one native producer among visible viewers.
Each viewer has at most three unretired frames and 4 MiB of admitted compressed
payload. An individual image must not exceed 2 MiB. There is one retained latest
image, and only one asynchronous owner event publication runs at a time. Slow
viewers resume from the newest independent image after cumulative decode
retirement returns credits. JPEG images have no prediction dependencies, so
discarding an unsent intermediate image is valid here.

Each `BrowserSessions` client supplies a consumer ID to `browserSessionEvents`.
The owner includes admitted consumer IDs in frame metadata. Rust filters those
IDs before enqueueing events into consumer mailboxes. A fast viewer therefore
cannot enqueue its frames into a slow viewer's mailbox. Semantic events still
reach all consumers. Only the small `surfaceReady` event is replayed; pixel
payloads are never replayed. The readiness event is delivered after the
collector attaches, preventing a static first image from racing the Watch.
The consumer registry entry is removed when its last collector is cancelled.
The route addition advances the peer compatibility ledger to revision 37.

## Decode and lifetime

Each mounted viewer has a separate frame notifier, avoiding browser toolbar and
workspace rebuilds on image delivery. `BrowserSurfaceImageController` permits
one decode and one replaceable pending image. It displays completed images even
while a newer image is pending, then retires the completed input. Retirement is
not a claim of physical scanout. Superseded pending images retire cumulatively
with the next completed image. Visibility generations discard late completions.

The widget observes retained-page `TickerMode` and application visibility.
Hiding or disposing it immediately stops local decoding and sends `surfaceStop`.
The last viewer stops native screencast capture while retaining browser page
state. A one-second feedback heartbeat renews a static-page lease; an owner
expires a disconnected viewer after eight seconds. A reactivated viewer gets a
new ID and independent credits. Reverse input respects writer pause, and pending
feedback is coalesced rather than accumulating heartbeat messages. Capture and
decode errors are reported explicitly and stop the failed stream.

## Validation

Targeted Flutter regressions exercise frame/byte admission, independent slow and
fast viewers, cumulative and invalid acknowledgements, publication stalls,
latest-frame coalescing, static lease expiry, cancellation during native open,
single decode ownership, and visibility generations. Rust tests exercise actual
consumer mailbox filtering, non-replayed pixels and subscription cleanup.
WebView C++ changes are checked using MSVC `/Zs` against the configured Flutter,
WebView2 and Windows SDK headers.

On 2026-12-01, all 48 targeted Flutter regressions passed, including the native
event-channel bridge and paused reverse writer. The Rust consumer isolation
test, proxy Cargo check, append-only peer revision check and MSVC syntax checks
also passed. Proxy clients were regenerated from the annotated route contract.

These checks do not establish measured throughput, CPU/GPU usage or end-to-end
latency. Live WebView2 screencast behavior on hidden owner windows, animation,
resize and multiple viewing devices still requires an updated native application.
Other browser-owner Hosts need their own compressed compositor stream provider;
this change does not add a non-Windows owner capture implementation.
