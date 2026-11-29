# Desktop video helper binary IPC

Windows, macOS and Linux video helpers use one binary stdout contract decoded by
`hosts/common/device_video.rs`. This replaces the desktop video payload's base64
encoding, per-packet JSON objects, JSON parsing/cloning and base64 decoding.
Commands on stdin stay JSONL because they contain only small control metadata.
The startup command is `video_worker`; no protocol guessing or legacy payload
conversion is performed. Capture/input/snapshot `surface_worker` processes keep
their separate contract. ODV2 adds continuous output with independent feedback;
the associated Watch/Push routes are documented in [video push](device-video-push-design.md)
and advance the peer protocol to v36.

## Response format

All integers are unsigned little-endian and written field by field, without
native struct padding. Each response starts with:

| Field | Size | Meaning |
| --- | --- | --- |
| magic | 4 bytes | ASCII `ODV2` |
| kind | u32 | 0: control JSON; 1: binary video batch |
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

The reader permits at most 120 packets and 8 MiB total compressed bytes per
batch, validates all lengths before payload allocation, and rejects empty packets,
unknown flags, extra bytes, unsupported versions and truncated responses. Native
encoder queues retain their existing 60-packet/8-MiB budgets and epoch/IDR recovery.
Sequence numbers and timestamps retain full u64 precision instead of crossing
JSON floating-point numbers in the Windows helper.

## Ownership and synchronization

The Windows helper swaps its output deque into a returned batch under the queue
mutex, then writes the retained vector allocations after releasing that mutex.
macOS retains compressed `Data` in typed packets and writes a drained batch;
Linux retains compressed `bytes` and writes them directly after draining its
condition-protected queue. None constructs a base64 video string or a complete
serialized batch payload buffer. Windows stdout is explicitly in binary CRT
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

Android's callback/JNI provider and on-demand AI snapshots use different Host
boundaries and retain their existing representation in this change.

## Verification

`tools/tests/test_device_video_pipe.py` exercises the production Linux binary
writers without importing GStreamer/X11. It checks every byte value, embedded
newlines, multiple AU boundaries, UTF-8 control metadata, empty batches, full u64
precision, fragmented reads, truncation and invalid envelopes. The Windows
device fixture uses the same binary response format when a rebuilt native helper
is available.

Rust decoder unit tests in `hosts/common/device_video.rs` additionally cover
allocation bounds, packet flags/counts and trailing bytes. Native C++/Swift
compilation, Rust tests and full-device playback must be run separately;
the Python framing checks do not establish those results or a measured FPS gain.
