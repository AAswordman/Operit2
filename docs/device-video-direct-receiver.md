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
[ODV1 binary framing](device-video-helper-ipc.md).

## Platform ownership

| Receiver | Direct decode and presentation |
| --- | --- |
| Windows | Microsoft H.264 Media Foundation decoder with the Flutter adapter's D3D11 device manager; require DXGI output samples. Retain only the latest decoded sample, then convert NV12 directly into the shared BGRA Flutter texture when the raster thread requests a frame. Live rendering does not use MDK or the ordinary texture's extra `CopyResource`. |
| Android | Select an explicitly hardware-accelerated AVC component with MediaCodecList metadata, then use NDK MediaCodec directly with the Flutter Surface. Release output immediately; no GL renderer or MDK decoder. Hardware metadata selection requires Android API 29+. |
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

Pending work is bounded by eight unresolved access units, a 32 ms source-PTS
span, and 8 MiB of queued compressed payloads. Output completion retires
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

Windows drains all available asynchronous encoder events before pacing another
capture frame. Previously a loop handled one event and slept for 1 ms, adding
delay when input/output events accumulated. Capture deadlines now advance on
the existing timeline rather than always adding one full interval to the late
current time. The 1 ms idle polling itself still exists.

The service accepts FPS budgets through 120, Windows advertises a 120 FPS
capture budget, and the viewer's controls expose 120 FPS and up to 50 Mbps.
These are configurable upper bounds, not a claim that the monitor, encoder,
receiver and network sustain them. Existing default quality settings remain.

## Verification boundaries

The standalone native queue regression covers transferred buffer ownership,
unresolved hardware output, prediction resets, idle timestamp gaps, Surface
recreation and destruction before close returns. Flutter controller tests cover
epoch resets and key-frame feedback without replacing the presentation owner.
Native syntax checks exercise Windows, Android and OpenHarmony SDK headers.
These checks do not establish hardware output correctness or timing.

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
