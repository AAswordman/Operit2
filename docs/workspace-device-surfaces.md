# Workspace device surfaces

**Integration status (2026-11-29):** the viewer now consumes continuous H.264
video through the existing route and the native video plugin. Windows hardware
encoding to Android hardware decoding, Android hardware capture/encode/decode,
and Android packets decoded on Windows have device smoke coverage.
Android main-app texture integration and sustained network/thermal behavior still
require validation. The Windows main app has displayed the live desktop through
the artifact page and native Flutter texture. See
[Remote desktop video pipeline](remote-desktop-video-pipeline.md) for the reference
implementation findings and remaining acceptance criteria.

Device interfaces are workspace artifacts alongside terminals and browser pages.
The main action opens the local primary screen; the dropdown discovers all attached screens and
native windows on online members of the device space. Each artifact retains its
execution owner and an explicit window ID. An absent window ID means only the
system primary screen, independently of the UI automation Host's selected window.
Explicit screens use `display:<native display ID>` in the existing target field;
window identities retain their native format. The Host enumerates screens through
`list_displays`, and `listDeviceSurfaces` returns these alongside the native windows.
The picker offers “选择屏幕” with one entry per screen, its name and dimensions,
while the viewer's “切换屏幕” menu reuses that inventory on the current owner.
Selecting another screen releases the old input and video lifetimes before
binding capture and input to the new screen. A disconnected selected screen
reports an error and requires a new selection.
The picker, workspace tab and return action label this target as “主屏幕”.
Windows resolves a display device name to one WGC monitor; macOS resolves one
ScreenCaptureKit display ID; Linux/X11 uses native XRandR 1.5 monitor identities
and physical rectangles. The absent target selects each system's primary screen.
Android uses `DisplayManager` IDs; secondary displays require the existing
authorized shell/Root capability, and output-only video mirror displays are
excluded from discovery.
Video, on-demand surface snapshots and pointer coordinates use that same
single-screen geometry. Additional monitors are not joined into the video or
included in its resolution and bitrate budget.

An artifact can move between workspace panes or open in a dedicated Flutter
page. The dedicated page uses the same controller and target, without starting
another capture task. Closing a page detaches its viewer; closing an artifact
does not close the captured application, window, virtual display or desktop.
Navigation state follows the existing process-local workspace session store.
The viewer menu can lock both video and input to another window on the same
owner, switch to another attached screen, or return to the primary screen. Changing the target ends the old input
lease before opening the new target.

## Architecture

`RuntimeDeviceSurfaceService` exposes discovery, capabilities, cold video Watch and independent feedback Push, an on-demand snapshot and a reverse input stream. Each method declares the existing
`operit_core_route(target = targetNodeId, permission = "target:runtime.execute")`
annotation. Generated clients, target routing, membership checks and reverse
stream lifetime are shared with the existing browser and terminal services.
There is no new remote desktop transport or device-specific Router branch.
Peer revision 36 records the continuous video and feedback signatures in the existing ledger;
the Link envelopes and transport representation are unchanged.

`UiAutomationHost` owns both AI automation and device surface access. Its new
explicit-target capture/input methods do not read or mutate the legacy AI window
selection. Existing `Tools.UI` and `Tools.device(nodeId).UI` continue to use that
same Host and its native providers. A surface input may also carry a semantic
`UiAction`; focus changes are rejected because an input stream's target is fixed.

Native work runs through `HostRuntimeTaskSchedulerHost`, outside the Core chat
lock. Capture and input use separate native execution channels. Desktop helpers
remain alive across requests so native accessibility libraries and capture
connections are not reloaded for every frame or pointer event.

## Control ownership and lifecycle

Pages initially observe. The explicit take-control action opens one caller-owned
reverse stream. The Host grants a unique manual control lease, exclusive across
all windows of that device. Another page's takeover fails explicitly. AI input
reports that a user is controlling the device while that lease is held. Reads
and native window discovery remain available.

Normal stream closure releases held keys/buttons before completing. A cancellation
guard schedules cleanup through the Host even when the routed future is dropped.
Cleanup carries the lease identity so delayed cleanup cannot release a newer
controller's lease. Native input batches also validate that identity under the
same Host lock as release, so queued input from an ended lease cannot run later.
A client input queue preserves key/button transitions,
coalesces consecutive pointer movement and bounds queued transitions. A blocked
input queue releases control and reports the failure. Input failures are shown
as a notice while video continues. The first error is preserved even when the
stream has already closed by the time the client requests cleanup.

Losing focus releases pressed input while capture continues. Hidden tabs and a background application close
the video session and input stream. Native readers expire after fifteen seconds
without feedback, releasing capture/codec resources. Showing a hidden tab reconnects its
viewer. Provider/route failures remain visible until an explicit retry.

## Input and coordinates

Frames carry both encoded dimensions and the original native input dimensions.
The Flutter geometry mapper excludes letterbox bars and applies local zoom/pan
before converting back to native coordinates. Resizing a viewer does not resize
the captured desktop or window. Pointer-up coordinates remain bounded when a
drag leaves the image.

Mouse input supports movement, left/right/middle transitions and scrolling.
Physical keys use USB HID usages; the receiving Host maps them to native keycodes
and lets its operating system apply its keyboard layout. The shortcut menu
provides Ctrl/Cmd combinations and Alt+Tab. Local operating-system reserved
shortcuts may be intercepted before Flutter receives them; the menu can submit
supported combinations explicitly. Unicode text has a separate action.

In direct touch mode, a one-finger swipe pans the picture locally, including in
view-only mode. A two-finger pinch scales around its centroid. Pinching below the
minimum scale adds resistance; lifting the last finger starts a short animated
return to the fitted scale. Touch-count changes retain the current transform.
After takeover, a tap clicks the source pixel under the finger. Holding then
moving drags remote content; a stationary hold submits a secondary click on a
desktop or a native long press on Android. Trackpad mode moves a local cursor
with one finger, taps at that cursor and scrolls with two fingers.
Trackpad motion follows raw single-touch deltas, including movements below the
drag recognition threshold and the remaining finger after a two-finger gesture.
Physical mouse hover repaints the local trackpad cursor immediately.
Authorized Android shell/Root uses native InputManager mouse hover, button/drag,
wheel and physical-key injection, with direct touchscreen strokes for AI actions.
The separate accessibility capability uses continued Accessibility strokes
so a drag is not split into unrelated swipes. The viewer reads native capabilities
to offer system keys and choose physical-key versus navigation-key behavior.

The bottom bar exposes takeover, keyboard input and shortcuts with theme typography
and 48 logical-pixel touch targets. Window selection, viewing modes and capture
settings stay in the overflow menu. Shortcuts open a bottom sheet that stays open
for repeated key presses.

Keyboard input attaches directly to Flutter's system text-input connection, without
a local text field or send dialog. IME composition stays local until committed;
committed Unicode text, backward deletion and Enter use the existing ordered input
stream. Changing target, losing control or leaving the foreground closes the IME.
All providers report insertion semantics: Android providers preserve the
focused field's selection and untouched text; Linux uses AT-SPI caret insertion.
The AI `set_input_text` operation continues to replace the complete requested field.

## Capture and performance

Native capture and hardware H.264 encoding run continuously, independently of
route round trips. A continuous Watch sends bounded compressed access units
with presentation timestamps, sequence numbers and keyframe flags. Native queues
are limited to 60 packets/8 MiB. Overflow clears dependent packets, increments the
stream epoch and requests an IDR. The viewer holds the picture and skips
dependent packets until the same decoder can resume at that keyframe.
Link carries the existing binary byte field. Windows, macOS and Linux video
helpers send compressed access units through the same bounded binary pipe
contract, without JSON/base64 video payloads. The helper transfers each drained
batch out of its encoder queue before writing, so pipe backpressure does not
hold the encoder output lock. Rust reads each payload directly into its packet
allocation and moves the allocation into the existing service/Link model.
Small controls and open metadata remain JSON; raw video pixels stay native.
See [Desktop video helper binary IPC](device-video-helper-ipc.md) for the framing
and verification boundaries. The Android callback provider is a separate
integration and still uses its existing JSON/base64 representation.

The fvp distribution boundary submits complete H.264 access units directly to
platform hardware decoders. Dart MPEG-TS packaging, MDK demuxing and the MDK
playback clock have been removed from live video. Native input queues include
unresolved decoder output in their limits and request a replacement key frame
after overload. Windows converts decoded NV12 directly into its shared Flutter
texture; Android/OpenHarmony use decoder Surfaces, Apple retains native pixel
buffers, and Linux imports VAAPI surfaces for rendering. The browser uses
WebCodecs and canvas. See [Direct access-unit receiver](device-video-direct-receiver.md)
for dependencies, ownership and verification limits.

Maximum width reopens the session. FPS and bitrate budgets apply live to capture
pacing and the encoder. Independent retirement feedback releases the sender window.
Android thermal status also limits FPS. The viewer exposes the
capture limits in its menu, including budgets up to 120 FPS and 50 Mbps.
Hardware selection failures remain explicit errors.

H.265/HDR negotiation, a separate cursor transport, audio forwarding, receiver
thermal feedback, editable touch-key layouts and network/thermal endurance tests
remain unfinished. Hardware smoke tests do not establish interactive WAN latency.

Input diagnostics use the `DeviceSurface` tag on the viewer and owning runtime.
They record channel opening/closure, ignored interaction reasons, outgoing
batches, Host dispatch/acceptance and failures with the locked window ID. Motion
logs are limited to once per second; button/key transitions remain visible.
Host acceptance means the provider accepted the batch, not that an application
changed its UI. Windows checks the locked HWND for response and input privilege
when control opens. The native error retains the HWND and Win32 code.

## Native providers

| Owner | Capture | Input and current limits |
| --- | --- | --- |
| Windows | WGC HWND or primary monitor, D3D11 NV12 conversion and hardware Media Foundation AVC; capture adapter matched by LUID | Primary-screen control uses native physical input. Locked windows receive pointer, wheel, key and text messages within the selected window hierarchy without activating it or moving the local cursor. Pointer coordinates match the captured DWM frame. Window message delivery covers the client area. Apps and shortcuts that require physical input or foreground state use primary-screen control. Protected/secure desktops are outside the supported scope. |
| macOS 12.3+ | ScreenCaptureKit, Metal/CoreImage composition and hardware-required VideoToolbox AVC | Quartz physical keys/pointer and Unicode insertion. Requires Screen Recording, Accessibility and applicable Automation grants. New video path has not been compiled or device tested on macOS. |
| Linux/X11 | Native MIT-SHM/XComposite to bounded GStreamer appsrc; VA/NVIDIA GPU conversion and AVC encode | Bundled native provider and plugins; XTest keyboard/pointer activates the selected native window. X11 pixels cross CPU memory and are not zero-copy. Real X11/AT-SPI checks cover discovery, stills, text, input and preview EOF. GPU video remains unverified on real hardware. |
| Linux/Wayland | Authorized desktop portal / PipeWire into the native hardware pipeline | Capture and input share one portal-selected node and logical coordinate mapping. Media caps permit negotiated DMA-BUF input; zero-copy interoperability and actual compositor behavior require hardware validation. |
| Android 11+ | One authorized MediaProjection VirtualDisplay, EGL GPU fan-out to a hardware AVC Surface encoder; AI snapshots read pixels only on demand. Hosted displays have a separate native mirror consumer on Android 12+. | Authorized shell/Root uses exact-display native input and advertises physical keyboard injection; the ordinary app capability uses accessibility touch/navigation. Shell automation integration has source checks only. Qualcomm capture/decode and exact hosted-display mirror tested on Android 14. Rotation lifecycle still requires device validation. |
| iOS / OpenHarmony / Web | No system UI Host is currently registered | These platforms can view/control a connected supported owner through the generated route. Device-wide control as an owner still requires an authorized native provider; missing capabilities report an error. |

Android companion protocol 4 / version 2.0.8 includes the surface operations and
separate capture/input queues. The app checks that exact companion interface;
install/update it through the existing UI automation grant action.

## Verification

Focused tests cover native input lease release on EOF/cancellation, target
retention, invalid input, letterbox/zoom mapping, video epochs/timestamps,
hidden-view cleanup, motion coalescing and reverse stream closure. Windows tests
send clicks, physical keys, Unicode and held-key release only to a test-owned
native window and verify exact client coordinates.

`tools/tests/run_android_video_smoke.py` builds an isolated test APK against the
production GPU/projection/encoder classes. Real-device coverage includes concurrent
AI snapshots, dynamic bitrate, forced IDR and hardware Surface rendering. Windows
packets were also decoded on the phone; saved Android packets use the production
Dart muxer and packaged Windows MDK decoder. These fixtures do not replace the
installed Android main application and do not prove its artifact page/texture lifecycle.

The exact hosted-display mirror smoke produced 99 encoded and 99 hardware-rendered
frames at 720x1080, verified nonblank source pixels and confirmed that closing
the video preserved the native source window. Test content uses fixed subdued
backgrounds and an ordinary moving progress bar; do not introduce flashing or
alternating high-contrast full-screen patterns.
