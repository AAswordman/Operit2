# Direct access-unit video receiver

The live viewer submits complete Annex-B H.264 access units to the fvp platform
plugin. It no longer creates PES/MPEG-TS packets in Dart, probes a media stream,
demuxes it or starts an MDK playback clock. Ordinary file/video playback is
unaffected. Platform selection stays inside the existing fvp distribution
boundary; the shared device controller uses `FvpLiveVideo`.

```text
existing binary Link packet
  -> Dart compressed Uint8List
  -> one allocation owned by fvp (FvpLiveAllocate)
  -> FvpLivePushOwned transfers ownership
  -> bounded native worker
  -> platform hardware decoder
  -> GPU surface / Flutter texture
```

This is not an end-to-end zero-copy path. Link still delivers compressed bytes
to Dart, Dart copies them once into plugin-owned memory, and platform codec
input buffers can require another compressed-data copy. Raw pixels never pass
through Dart. Local desktop helper IPC continues to use
[ODV2 binary framing](device-video-helper-ipc.md).

## Platform ownership

| Receiver | Direct decode and presentation |
| --- | --- |
| Windows | Microsoft H.264 Media Foundation decoder with the Flutter adapter's D3D11 device manager; require DXGI output samples. Convert NV12 on the decoder worker into three fixed BGRA slots. A lock-free single-producer/single-consumer queue retains at most two decoded pictures for display pacing, following Moonlight's balanced-mode budget. The raster callback takes one picture per refresh and queues one GPU copy into the stable shared Flutter texture; it performs no codec work, color conversion or application mutex acquisition. |
| Android | Select an explicitly hardware-accelerated AVC component with MediaCodecList metadata, then use NDK MediaCodec directly with the Flutter Surface. Drain up to 16 available outputs, release older outputs without rendering and submit only the newest to Surface; no GL renderer or MDK decoder. Hardware metadata selection requires Android API 29+. |
| macOS/iOS | Hardware-required VideoToolbox decompression; FlutterTexture retains the newest NV12 IOSurface CVPixelBuffer directly. No intermediate BGRA pixel buffer or Metal blit. The public hardware-required specification key requires iOS 17+; older iOS live receivers fail explicitly. |
| Linux/embedded Linux | libavcodec receives complete AVPackets directly, with a required VAAPI hardware context. GPU surfaces retain their AVFrame until MDK's renderer releases them; MDK is used only for GPU surface import/rendering. No AVFormatContext, demuxer or playback clock. |
| OpenHarmony | Hardware-category native AVC decoder, low latency enabled, output rendered directly into the native Surface. |
| Browser | WebCodecs accepts complete EncodedVideoChunks with original PTS and latency optimization. |

Linux builds require development packages exposing `libavcodec`, `libavutil`
and `libva` through pkg-config. Deployments must provide those shared libraries
in addition to the existing MDK runtime. VAAPI surface interop and runtime
library compatibility still need testing on the deployment distribution.

The native plugin must be rebuilt together with its Dart bindings: the new
`FvpLive*` exports are part of the local plugin ABI. An old fvp binary cannot
run the new receiver. Apple CocoaPods and Swift Package distributions share
the same codec implementation and link VideoToolbox.

## Input limits and recovery

One native worker owns codec open/input/output/flush/destruction. FFI input
never waits for a hardware input buffer. It transfers a plugin-owned allocation
to the worker, which frees it on every accepted/rejected path. Using the same
allocator for allocation and release matters on Windows, where Dart ffi's
`malloc` allocator uses CoTaskMemAlloc rather than the plugin's C allocator.

The receiver also reports cumulative input retirement for the independent
reverse feedback stream. Retirement means a packet was consumed by native
decoding or discarded with its prediction chain; it does not claim that the
picture has appeared on the physical display. Surface suspension must retire
discarded input too, otherwise the sender's outstanding window would stall.

Pending work is bounded by eight unresolved access units, 250 ms of actual local
waiting age measured by a monotonic clock, and 8 MiB of queued compressed payloads. Output completion retires
outstanding timestamps, so an idle desktop's timestamp gap does not create a
false backlog. Decoder-side asynchronous output is included in the outstanding
frame limit, rather than counting only packets waiting in the worker queue.

Overload clears the whole compressed prediction chain, flushes decoder state,
and waits for an independent key frame. The controller sends the existing
`requestKeyFrame` feedback. Sender epoch changes also reset decoder references.
Predictive packets are never arbitrarily discarded followed by decoding their
dependents. The last displayed picture remains until a new decoded picture is
available. Browser overload uses the same key-frame recovery contract.

Android Surface cleanup joins the codec worker before the Surface is released,
retains the receiver identity, and requests a key frame when a replacement
Surface is attached. Closing a session stops decoding before unregistering
the texture and disposing its rendering handle.

## Sender and budget changes

The Windows encoder worker pulls frames directly from the capture pool at its
admission cadence, draining at most the pool's three slots to select the newest.
FrameArrived only signals the worker event; it never acquires a frame or stores a
shared latest-frame object. There is no capture-frame application mutex. Encoder output and pipe writing retain their independent synchronization.

Windows presentation retains the protected D3D11 immediate context: decoder
conversion and raster copies enter the same ordered GPU command stream. Slot
ownership is exchanged atomically, and only the raster thread writes the shared
Flutter output texture. A slot is returned to the producer after its prior copy
has been queued. The three private slots bound memory. At most two decoded pictures
wait for raster consumption; a full queue skips conversion of the newly decoded
picture without dropping compressed prediction dependencies. Pictures older than
50 ms are retired on the consumer after a raster stall. Admission coalescing is
reported separately from successful queue submission. This does not count screen scanout.
Flush remains necessary for cross-device shared-texture visibility, but only
runs when a new frame is copied rather than on every unrelated UI redraw.

Windows subscribes to asynchronous encoder events with BeginGetEvent/EndGetEvent.
The callback queues bounded event metadata and signals a session event; it does
not call ProcessInput, ProcessOutput or graphics APIs. The capture worker detaches
the metadata queue before executing driver work. GetEvent(NO_WAIT) was measured
to block this worker for 25–50 ms on the AMD MFT despite its nonblocking flag.
Encoder shutdown cancels the subscription before releasing the callback owner.
Capture deadlines now advance on
the existing timeline rather than always adding one full interval to the late
current time. A per-session high-resolution waitable timer bounds the polling wait to 2 ms with
pending encoder input and 4 ms while idle; frame arrival and encoder notification
signals can wake it earlier. Capture deadline waits retain submillisecond precision.
Ordinary sleep_for was measured to wait about 15 ms despite a 2/4 ms request.
See [self-capture measurements](device-video-self-capture-measurement-2026-12-01.md)
for actual frame rates, controlled before/after results and remaining capture limits.

The service accepts FPS budgets through 120, Windows advertises a 120 FPS
capture budget, and the viewer's controls expose 120 FPS and up to 50 Mbps.
These are configurable upper bounds, not a claim that the monitor, encoder,
receiver and network sustain them. The viewer defaults to 60 FPS, a 2560-pixel
maximum width and 12 Mbps; the width menu supports up to 3840 pixels. See
[macOS capture research](macos-high-fps-research.md) for Retina sizing and the
direct NV12 sender path.

### Adaptive encoder bitrate

The source session now treats the viewer's `bitrateKbps` as a ceiling. A small
single-viewer policy follows the rules in
[RustDesk 1.5.3 video_qos.rs](https://github.com/rustdesk/rustdesk/blob/1.5.3/src/server/video_qos.rs):
two consecutive excess-delay samples confirm a bitrate reduction, adjustments
have a three-second cooldown, and severity selects a 5–50 percent reduction.
Recovery requires a moving screen (>2 admitted frames in the preceding second)
and low excess delay, increases by 5/10/15 percent capped at 150 kbps per
adjustment, and stops at the user's ceiling. The lower bound is the existing
256 kbps Host contract. FPS and geometry retain their existing explicit budgets
and thermal controls.

One admitted video sequence per second acts as a probe. Its cumulative native
retirement reply measures source admission through reliable Link delivery,
receiver input consumption/discard, and reverse feedback. It includes application
and decoder scheduling: it is neither a pure network RTT nor display latency.
All timestamps use the source Host monotonic clock, so device clocks need no
synchronization. A 20-reply baseline window follows RustDesk's rule for aging
old minima without learning a steadily rising queue as the normal path delay.
Duplicate acknowledgements never create fresh samples. With a probe outstanding,
the second one-second tick beyond two seconds can reduce bitrate; a late reply
for an already braked probe does not reduce it again or age the baseline. An
idle screen with no outstanding probe does not trigger timeout reductions.

The policy uses the existing `VideoWindow` lock and existing reverse feedback;
it adds no timer, transport, per-frame Host call or platform branch. Native
`update_surface_video` receives the adaptive target rather than the user cap.
Receiver credits now use the settled delivery baseline plus 80 ms at the selected
FPS, clamped to 2–32 packets; the 4 MiB byte credit and prediction recovery remain.
The reliable transport's existing in-flight bytes still have to drain after a
rate reduction. Encoder targets are not strict on-wire bandwidth limits.

For comparison, the reviewed
[Sunshine RTSP setup](https://github.com/LizardByte/Sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/rtsp.cpp#L1219)
adjusts the negotiated fixed bitrate for FEC/audio/overhead. Its legacy
[loss-statistics handler](https://github.com/LizardByte/Sunshine/blob/738edb646494753fed1a4e4155389ae8e6e11fba/src/stream.cpp#L1205)
logs the report, while
[Moonlight's control stream](https://github.com/moonlight-stream/moonlight-common-c/blob/ff760406382ab819c1d371e954ac6a3de4f9984a/src/ControlStream.c#L1621)
sends FEC status and reliable RTT pings. These paths do not provide an encoder
ABR controller that can simply be plugged into the existing reliable Link.

## Verification boundaries

The standalone native queue regression covers transferred buffer ownership,
unresolved hardware output, prediction resets, idle timestamp gaps, Surface
recreation and destruction before close returns. Flutter controller tests cover
epoch resets and key-frame feedback without replacing the presentation owner.
Native syntax checks exercise Windows, Android and OpenHarmony SDK headers.
These checks do not establish hardware output correctness or timing.

The Windows decoded-picture queue regression verifies two-picture burst pacing,
stale-picture removal and untorn slot ownership across 200,000 concurrent publications. A standalone Windows
capture-helper smoke produced 20 H.264 packets using NVIDIA hardware encoding
after removing the FrameArrived callback. This validates direct capture-pool
polling, not full-application presentation or desktop responsiveness.

Deterministic bitrate-policy tests cover high baseline latency, isolated jitter,
confirmed congestion, cooldown, bounded recovery, manual ceilings, idle screens,
duplicate progress, stalled/late feedback and baseline aging. They do not measure
convergence on real Wi-Fi/cellular links or prove hardware encoder response.

No full application build, live 1440p120 session, measured glass-to-glass latency,
Apple runtime test or Linux VAAPI runtime test is included in this change.
The old MPEG-TS muxer and its TS-specific smoke fixtures have been removed;
recorded-stream smoke results for that old receiver do not validate this one.

Reaching 2560x1440 at 120 FPS with a 20 ms glass-to-glass target still requires
measurement of capture, encoder, route transit, decoder output and display
scanout. The concurrent transport work switches delivery to `watchDeviceVideo`
with a separate reverse retirement/feedback stream. Ordered transport and route
queuing still need measurement. Compare actual GPU encode timings before
choosing a direct NVENC/AMF/QSV encoder backend.
