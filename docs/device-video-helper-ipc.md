# Native video binary IPC

Windows and macOS video helpers use one binary stdout contract decoded by
the shared Host-contract `UiVideoWire` reader. Desktop workers use it through
`hosts/common/device_video.rs`; Android uses it through the typed owner video read. This replaces the desktop video payload's base64
encoding, per-packet JSON objects, JSON parsing/cloning and base64 decoding.
Commands on stdin stay JSONL because they contain only small control metadata.
The startup command is `video_worker`; no protocol guessing or legacy payload
conversion is performed. Capture/input/snapshot `surface_worker` processes keep
their separate contract. ODV2 adds continuous output with independent feedback;
the associated Watch/Push routes are documented in [video push](device-video-push-design.md)
and use a versioned peer protocol. Binary input batches and the new owner
video response are recorded in protocol revision 40.

The Linux native desktop provider carries the same ODV2 video payload inside
an OLU1 multiplexing envelope. Its 20-byte header is `OLU1`, u32 kind, u64 ID,
u32 payload length, all little-endian. Kind 0 carries a JSON command reply keyed
by request ID; kind 1 carries an ODV2 payload keyed by native video session ID.
`hosts/linux/src/ui_native.rs` dispatches command replies separately from bounded
video consumers. One process therefore owns the portal authorization used by
both capture and input. Linux does not start legacy `surface_worker` or
`video_worker` Python processes. See [Linux native runtime](linux-native-device-surface.md).

## Response format

All integers are little-endian (cursor x/y are signed i32) and written field by field, without
native struct padding. Each response starts with:

| Field | Size | Meaning |
| --- | --- | --- |
| magic | 4 bytes | ASCII `ODV2` |
| kind | u32 | 0: control JSON; 1: binary video batch; 2: cursor state |
| body length | u32 | Exact number of bytes following this header |

Control bodies contain the existing UTF-8 `{"result": ...}` or `{"error": ...}`
metadata, limited by the Rust reader to 64 KiB. Video bodies start with a 24-byte
batch header:

| Field | Type |
| --- | --- |
| source width | u32 |
| source height | u32 |
| stream epoch | u64 |
| thermal status | u32 |
| packet count | u32 |

Each packet has a 24-byte header followed immediately by its original compressed
access-unit bytes:

| Field | Type |
| --- | --- |
| sequence | u64 |
| presentation timestamp, microseconds | u64 |
| flags | u32; bit 0 is keyframe, other bits must be zero |
| payload length | u32 |
| H.264 access unit | `payload length` bytes |

The reader permits at most one packet and 8 MiB total compressed bytes per
batch, validates all lengths before payload allocation, and rejects empty packets,
unknown flags, extra bytes, unsupported versions and truncated responses. Native
encoder queues bound pending encoding plus output to three frames and 8 MiB;
output older than 200 ms resets the whole prediction chain and requests IDR.
Sequence numbers and timestamps retain full u64 precision instead of crossing
JSON floating-point numbers in the Windows helper.

## Ownership and synchronization

The Windows helper moves one output packet under its queue mutex, then writes
its retained allocation after releasing that mutex.
macOS retains compressed `Data` in typed packets and writes one retained packet;
Linux maps complete encoded GstBuffers and frames each access unit with the
native ODV2 writer. Video payloads never pass through JSON or base64. Windows stdout is explicitly in binary CRT
mode, preventing newline translation from changing encoded bytes.

The Rust reader reads each access unit into its final `Vec<u8>`, validates the
batch and moves the vectors through `UiVideoBatch` into the service response.
Its response channel is bounded to one item. Open retains a 20-second control
response deadline. After start_surface_video, a dedicated output forwarder consumes
unsolicited video; update_surface_video writes independent small controls and does
not wait for an output response. The Host drops the exact helper on session close,
including when its stdout is blocked by receiver backpressure. Native errors terminate
the subscription. There is no per-batch read command or replacement helper.

This is binary process IPC, not shared memory or an end-to-end zero-copy claim.
OS pipe copies, encoder output extraction, normal Link serialization and the
direct native AU receiver path still exist. Cross-process shared memory would
require a separate lifetime, ownership and synchronization design. No such
mechanism is needed to remove text encoding from compressed video.

Android's hardware callback queues compressed ByteArrays. A dedicated owner
video read waits on a services worker, constructs the same ODV2 envelope outside
the queue lock and returns a ByteArray through MethodChannel. Dart retains it as
Uint8List and the generated owner response uses MessagePack binary bytes. The
Rust owner adapter validates exactly one ODV2 envelope with no trailing bytes;
there is no JSON or Base64 video payload or legacy decoder. Small configuration
controls and on-demand AI snapshots keep their separate Host contracts.

Cursor kind 2 uses the common 24-byte batch header with packet count zero, then
revision u64, x/y i32, width/height/hotspotX/hotspotY u32, visibility u32 and payload
length u32. A shape has RGBA color followed by an equally sized RGBA inversion
mask (8 bytes/pixel total, at most 256×256). Position-only events have zero shape
bytes. The reader validates lengths, visibility and shape hotspots before delivery.

## Verification

`tools/tests/test_device_video_pipe.py` compiles the production Linux framing
header into a small standalone fixture. It checks every byte value, UTF-8 errors,
full u64 precision, fragmented reads and truncation without loading GStreamer/X11. The Windows
device fixture uses the same binary response format when a rebuilt native helper
is available.

Rust decoder unit tests in `hosts/common/device_video.rs` additionally cover
allocation bounds, packet flags/counts and trailing bytes. Native C++/Swift
compilation, Rust tests and full-device playback must be run separately;
the Python framing checks do not establish those results or a measured FPS gain.
