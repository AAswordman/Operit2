# Remote desktop video pipeline

Status: implementation and device integration, 2026-11-29. The artifact viewer
now uses continuous H.264 through annotated service methods and the existing
Link transport. Windows WGC/D3D11/Media Foundation hardware encoding, Android
EGL/MediaCodec Surface capture and hardware decoding have real-device smoke
results. The production Dart MPEG-TS muxer and packaged Windows MDK D3D11
decoder also accept the recorded access units. This is not yet full application
or all-platform acceptance: Flutter texture
lifecycle, network latency, macOS/Linux execution and mobile endurance remain
separate verification items. Current implementation details are recorded in
[Workspace device surfaces](workspace-device-surfaces.md).

The 2026-11-30 desktop helper update replaces video JSON/base64 payloads with
[bounded binary IPC](device-video-helper-ipc.md) on Windows, macOS and Linux.
This changes local compressed-data transport; it does not establish a measured
capture, playback FPS or latency improvement by itself.

The subsequent receiver change replaces the Dart MPEG-TS/MDK playback chain
with [direct native access-unit decoding](device-video-direct-receiver.md).
The old TS receiver smoke results above are historical; they do not validate
the replacement. Platform decoder code and queue/controller tests now exist,
but full application and live hardware performance acceptance remain pending.

The subsequent [continuous push change](device-video-push-design.md) replaces
per-batch video Calls with a cold Watch and independent typed feedback Push.
It bounds admitted video by AU count and bytes and ties capture cleanup to Watch
cancellation. Runtime and local pipe checks do not establish measured device latency.

## Evidence from reference implementations

RustDesk was inspected at commit
[`ef49275ddba2e306874e2f476997253229096ed2`](https://github.com/rustdesk/rustdesk/tree/ef49275ddba2e306874e2f476997253229096ed2).
The following are source observations, not assumptions about every RustDesk
configuration:

- [`libs/scrap/src/dxgi/mod.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/libs/scrap/src/dxgi/mod.rs)
  distinguishes mapped CPU frames from D3D11 texture output. Its texture path
  retains the captured texture instead of requiring an RGBA readback.
- [`libs/scrap/src/common/vram.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/libs/scrap/src/common/vram.rs)
  supplies GPU texture input to the encoder and emits H.264/H.265 access units
  carrying presentation timestamps and keyframe flags.
- [`src/server/video_service.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/src/server/video_service.rs)
  connects capture, negotiated encoding, subscribers and frame feedback. Its
  `VideoFrameController` tracks receiver progress; sending video does not mean
  that a frame has been presented.
- [`src/server/video_qos.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/src/server/video_qos.rs)
  uses per-viewer feedback, excess delay and sustained congestion to adjust
  bitrate and FPS. It explicitly accounts for the fact that lowering FPS alone
  does not necessarily reduce a bitrate-targeted encoder's traffic.
- [`src/flutter.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/src/flutter.rs)
  registers native pixel-buffer/GPU renderers. GPU texture presentation is a
  distinct path from producing images in Dart.
- [`flutter/android/app/src/main/kotlin/com/carriez/flutter_hbb/MainService.kt`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/flutter/android/app/src/main/kotlin/com/carriez/flutter_hbb/MainService.kt)
  currently sets `useVP9 = false`. The active path reads the latest ImageReader
  frame and passes raw data through JNI. The VP9 callback's sending call is
  commented out. Copying this branch would not establish hardware encoding.
- [`libs/scrap/src/common/mediacodec.rs`](https://github.com/rustdesk/rustdesk/blob/ef49275ddba2e306874e2f476997253229096ed2/libs/scrap/src/common/mediacodec.rs)
  still marks the encoder TODO, and its decoder reads CPU buffers and converts
  YUV to RGB. MediaCodec use by itself does not establish Surface output or
  freedom from CPU pixel copies.

The separate [hwcodec repository](https://github.com/rustdesk/hwcodec) was
resolved at `ec38ebaf2454269d4c5668a57e3813c6e5541be7`.
Its documented Windows VRAM path converts BGRA textures to NV12 on the GPU and
uses NVENC/AMF/QSV. Its low-latency settings include no B frames, limited async
depth and native real-time encoder settings. Device-memory compatibility still
depends on GPU adapter identity and driver support.

UU Remote is a product/interaction reference. Its public pages do not establish
its private capture or codec implementation:

- [Mobile control guide](https://uuyc.163.com/help/20241203/40220_1197649.html):
  separate desktop entry, orientation and an in-session toolbar.
- [Key mapping](https://uuyc.163.com/features/keyboard/): direct touch versus
  pointer mode, editable layouts, key positions, sensitivity and opacity.
- [Secondary-button mode](https://uuyc.163.com/help/20241203/40221_1197716.html):
  a held modifier can change touch into a right-button down/hold/up sequence.
  A long-press click alone does not implement this behavior.
- [Color mode](https://uuyc.163.com/features/color/): public capability limits
  depend on both endpoints and GPUs. A setting labelled true color is not proof
  of arbitrary H.264/H.265 chroma/profile support.

## Findings before the video implementation

This table records the initial investigation. The screenshot loop, projection
ImageReader path and missing appendBuffer wrapper listed here were subsequently
replaced/implemented for continuous video. Existing AI snapshot APIs remain
on-demand. The generic ordered transport and unsupported owner scopes still
need the verification described below.

| Existing component | Actual behavior | Consequence |
| --- | --- | --- |
| `DeviceSurfaceController` | One JPEG request followed by `instantiateImageCodec`, paced by bytes | Full-frame compression/decode and upload remain; FPS depends on a request round trip. No inter-frame coding or presentation feedback. |
| Desktop surface script helpers | JSON/base64 pixel responses; Windows CopyFromScreen/PrintWindow | Native APIs alone do not provide an efficient GPU video pipeline. Base64 and readback belong outside the video path. |
| Android accessibility screenshots | Synchronous snapshot service with platform cadence restrictions | Appropriate for AI snapshots, unsuitable as a continuous remote desktop video source. |
| `MediaProjectionCaptureManager` | ImageReader to Bitmap/PNG; owns a VirtualDisplay | Existing authorization can be reused, but continuous video needs a Surface capture owner. Creating a second projection display is not an acceptable workaround. |
| Windows browser surface capture | CapturePreview PNG on demand in `webview.h` | Browser routing can be shared; the current pixel producer is not a hardware video encoder. |
| Vendored fvp | Native hardware decoder selection and Flutter texture presentation | Useful receiver foundation. It requires verification for externally fed access units, timestamps, queue limits and native runtime ABI. |
| fvp `Player` bindings | `appendBuffer` exists in generated native bindings, but has no Dart wrapper | The official `stream:` API accepts media bytes. It is an integration candidate, not an already functioning remote player. |
| Core event/peer watches | Several paths use unbounded channels | A video producer must not flood ordinary watches. Transport backpressure and control fairness must be measured before continuous video is enabled. |
| Native ICE | Current data channel is ordered | Ordered delivery may accumulate latency under loss. Existing route/transport work must be evaluated generically; do not add remote-desktop special cases to Router. |

The [MDK stream API](https://github.com/wang-bin/mdk-sdk/wiki/Player-APIs#bool-appendbufferconst-uint8_t-data-size_t-size-int-options--0)
and its [stream example](https://github.com/wang-bin/mdk-examples/blob/master/Native/stream.cpp)
confirm externally fed media support. They do not prove that raw access-unit
timestamps survive demux, that arbitrary dependency frames can be discarded, or
that all packaged MDK runtimes expose the same ABI. These are receiver prototype
checks, before selecting this path as the common video presenter.

## Required architecture

The shared identity is an owner node plus an explicit surface target: desktop,
display or window. A capture/video session is a resource attached to that target;
it is not the global AI window selection. Human control and AI automation use
the same target geometry and native input provider, with exclusive input leases.
AI snapshots are still images derived on demand from the capture source; they
do not require turning the live viewer back into a screenshot loop.

The intended pixel chain is:

```text
native capture surface
  -> GPU crop/scale/color conversion
  -> hardware low-latency encoder
  -> bounded encoded access units through the existing route/Link
  -> native hardware decoder
  -> platform surface / Flutter texture
```

Shared Rust owns session identity, capability intersection, lifecycle and policy.
Host implementations own native surfaces, device handles, codecs, power/thermal
signals and presentation. Flutter owns controls, gestures and layout. GPU handles
stay local to a Host; encoded bytes cross devices. No shared platform branches,
new pairing/forwarding protocol or device-specific Router dispatch is needed.

The control interface should cover open/configure/feedback/close and the encoded
stream. Every operation uses the existing target annotation and generated
clients. Use existing binary fields for compressed data; extend the normal
compatibility ledger when the agreed service contract changes. Do not freeze
new route signatures before the two-endpoint native spike proves the model.

Opening a session requires both endpoints' actual codec capabilities: codec,
profile/level, bit depth, chroma, aligned dimensions, encoder/decoder identity,
hardware verification, output surface and low-latency support. Successfully
creating a codec by MIME type is insufficient: Android can select a software
implementation. H.264 8-bit 4:2:0 is a useful initial interoperability candidate;
H.265/4:4:4/HDR must be separately negotiated. No silent JPEG or software-codec
substitution when the selected hardware session cannot be opened.

## Platform implementation paths to validate

These are implementation targets, not claims that each provider exists today.

| Host | Continuous capture and encoding | Native decode/presentation |
| --- | --- | --- |
| Windows | Windows Graphics Capture for HWND/display capture, or Desktop Duplication for desktop capture; D3D11 textures; GPU BGRA-to-NV12 and scaling; a probed hardware Media Foundation MFT or GPU SDK encoder. Validate adapter LUID matching and multi-GPU copies. | D3D11 hardware decode and shared texture; vendored fvp's GPU texture path is a candidate. |
| macOS | ScreenCaptureKit buffers, VideoToolbox real-time hardware compression, IOSurface/CVPixelBuffer-compatible conversion; verify window content rectangles, shadows, points/pixels and color space. | VideoToolbox to CVPixelBuffer/Metal texture. |
| Linux | PipeWire/portal for Wayland and an explicit X11 capture provider; DMA-BUF where supported; validate VAAPI/NVENC buffer interoperability and GPU formats. Never describe XComposite CPU readback as zero-copy capture. | VAAPI/native GPU surface interop; verify actual Flutter renderer import path. |
| Android | User-approved MediaProjection into MediaCodec input Surface with a verified hardware encoder. Use GPU SurfaceTexture/EGL crop/scale only when needed. A single capture owner must share projection lifetime with snapshots and handle resize/rotation/revocation. Hosted display capture is a distinct authorized provider; Accessibility remains the input/tree provider. | MediaCodec output directly to Surface/SurfaceProducer, or an equivalently verified native backend. No YUV-to-RGBA-to-Dart-image loop. |
| iOS | Device-wide owner input is constrained by OS permissions; ReplayKit does not grant arbitrary control of other apps. State supported owner scope explicitly. | VideoToolbox/native texture as a viewing endpoint; ownership/input capability remains separate. |
| OpenHarmony | Investigate authorized AVScreenCapture, native codec input/output surfaces and NativeWindow/XComponent integration in the installed SDK. Existing screenshot code is not evidence of these capabilities. | Native decoder surface and Flutter texture integration require an SDK/device spike. |
| Web | Browser-authorized capture and actual WebCodecs/decoder capability intersection; device-wide native control cannot be inferred from browser capture grants. | Native browser video/WebCodecs output behind the viewing Host; shared business code does not branch for Web. |

Windows CopyFromScreen/PrintWindow and Android Accessibility screenshot loops must
not be retained as automatic video capture alternatives. A supported capture
provider may differ by explicit target and granted scope, and reports that scope.
Window mode and whole-desktop mode remain independent user choices.

Native API references checked alongside the source investigation:
[Windows capture-to-video](https://learn.microsoft.com/en-us/windows/uwp/audio-video-camera/screen-capture-video),
[ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit),
[Android MediaProjection](https://developer.android.com/media/grow/media-projection),
[Android codec identity](https://developer.android.com/reference/android/media/MediaCodecInfo)
and [Android thermal APIs](https://developer.android.com/games/optimize/adpf/thermal).
Android's documentation explicitly forbids multiple `createVirtualDisplay()`
calls on the same projection instance on Android 14+. The existing screenshot
manager and continuous video must share one authorized projection/display owner,
with GPU fan-out for multiple consumers where needed. A second independently
created display is not a compatible way to combine them.

## Latency, bandwidth and power policy

- Keep capture textures native, pool encoder/decoder surfaces, and release them
  predictably. Only compressed packets cross FFI/Link. Account for every full
  pixel copy; GPU acceleration does not imply a free GPU-to-CPU-to-GPU round trip.
- Use a sustained native capture session. Do not request one frame, wait for its
  network/decode completion, then capture again. Bound admission using receiver
  progress/credits so network RTT does not become the capture frame interval.
- Preserve access-unit boundaries, PTS, keyframe/config flags and stream epochs.
  Rotation, size and codec reconfiguration must publish new geometry/config
  before its pixels or input are accepted.
- Bound pending raw capture to the latest eligible source frame. Bound encoded
  bytes and decoder work. P frames reference earlier frames: never apply an
  image-style arbitrary oldest-packet drop. Overflow/reconfiguration must request
  an IDR and resume from its matching configuration, or stop with an error.
- Measure capture time, encode time, send queue, decode queue and presentation
  feedback separately. Do not subtract unsynchronized endpoint wall clocks and
  label the result latency. Use local monotonic timings and sequence feedback.
- Encoder bitrate, FPS, resolution and GOP are separate controls. Apply network
  adaptation with hysteresis from queue/delay evidence; lowering FPS alone is
  not sufficient for a constant-bitrate encoder. Keep input/control delivery
  responsive during large keyframes on the existing generic transport.
- Thermal/power signals are required on both endpoints. A cool sender does not
  imply a cool mobile viewer. Android thermal status/headroom, Apple thermal
  state and platform power modes belong to Hosts. A user-visible balanced/power
  policy caps pixel rate and FPS, then adjusts within negotiated limits; it does
  not secretly switch to CPU encoding. Thermal recovery requires hysteresis.
- Stop or suspend native capture/codec work for an invisible or backgrounded
  viewer according to session ownership. Multiple viewers of the same source
  share capture; share encoding only when their negotiated output matches.
- Avoid continuous full-frame hashing to detect an idle desktop. Use capture
  damage metadata/native change delivery where available, retain decoder output
  on static scenes and keep a deliberate refresh/keyframe policy.
- Send cursor shape/hotspot/position separately when the native source supports
  it. A local pointer overlay improves responsiveness without re-encoding the
  desktop on every mouse movement. Preserve cursor inclusion semantics per
  source to avoid a double cursor.

## Input and automation behavior

Direct touch, pointer/trackpad and relative mouse mode are separate mappings.
Expose configurable pointer gain, wheel gain and scroll direction. Long press,
two-finger click, drag lock and a held secondary-button modifier must have paired
down/up behavior. Configurable touch layouts can emit physical keys, combinations
and relative pointer motion. IME/Unicode text is separate from physical HID
transitions; remote OS layout owns physical-key interpretation.

On focus loss, disconnect, resize/rotation or control transfer, release only the
lease's held keys/buttons. Input coordinates carry the geometry epoch they were
mapped against; stale coordinates must not land on a newly rotated/resized
surface. AI selection should reference the same stable target and geometry,
while full desktop capture remains available. A snapshot read must not silently
retarget an active human input session.

## Delivery and verification order

1. Prove one native sender-to-receiver video path, starting with Windows hardware
   capture/encode to an Android hardware Surface decoder. Log actual encoder,
   decoder, GPU identities, pixel format and copy count. Preserve the existing
   device routing and input lease behavior.
2. Prove native receiver feeding/texture lifecycle and transport backpressure on
   the current Link. Select a packet/container representation from this result,
   then add the annotated resource APIs and generated models. No new side socket
   or custom negotiation/forwarding service.
3. Add Android Surface capture and desktop/window geometry epochs, sharing the
   existing permission/capture owner. Then add the macOS and Linux providers.
   Track OpenHarmony/iOS/Web owner and viewer capabilities explicitly.
4. Add feedback-driven bitrate/FPS, thermal/power policy, cursor channel and
   complete gestures/key mapping. Measure each change against the same scenes.

Suggested initial acceptance scenarios are static desktop, continuous scrolling,
dragging/resizing, typing, and full-screen motion at 720p/1080p 30 FPS. Test LAN,
relay, constrained bandwidth and packet loss, with a 20-minute mobile thermal
soak. Record presented FPS, p50/p95 input-to-visible response using external
measurement or matched local instrumentation, queue age, bandwidth, CPU/GPU,
power/temperature and dropped/recovery frames. No growing queues, stuck keys or
native resource leaks are acceptable. Numerical performance targets should be
set from the native spike and device class; none have been measured yet.

Native device smoke tests establish codec interoperability, actual hardware
codec identities and real Surface output. They do not establish full-app routing,
Flutter texture lifecycle or the sustained latency/power acceptance above.

## Local viewport gestures

The viewer handles local canvas motion independently of decoded video frames.
Direct touch uses one finger to pan the canvas; trackpad mode uses one finger to
move the remote cursor. In both modes, parallel two-finger movement scrolls the
remote target through the existing input stream. Separating or converging fingers
zooms the local canvas. Movement is sampled together at frame cadence before
classifying the gesture, because individual pointer packets arrive separately.
Once selected, scroll or pinch ownership remains fixed until the pointer count
changes. A scroll does not translate the canvas or synthesize a remote button drag.

The fitted video child retains its layout size and repaint boundary. A `Flow`
paint transform applies local pan and zoom; cursor painting has a repaint listener.
Gesture motion and elastic return update only these paint listeners and input
geometry, avoiding viewer builds and repeated video layout. Scroll diagnostics
use the same log rate limit as pointer motion. These changes remove work from the
gesture path; actual 60/120 Hz presentation still requires device frame timings.
