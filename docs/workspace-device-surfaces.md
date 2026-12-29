# Workspace device surfaces

**Integration status (2026-11-29):** the viewer now consumes continuous H.264
video through the existing route and the native video plugin. Windows hardware
encoding to Android hardware decoding, Android hardware capture/encode/decode,
and Android packets decoded on Windows have device smoke coverage.
Android main-app texture integration and sustained network/thermal behavior still
require validation. The Windows main app has displayed the live desktop through
the artifact page and native Flutter texture. Follow a session from the
[Core device surface service](../core/crates/runtime/application/src/services/RuntimeDeviceSurfaceService.rs)
to the [Flutter controller](../apps/flutter/app/lib/core/device/DeviceSurfaceController.dart).
The [verification section](#verification) lists platform-specific checks.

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

## Moss browser window

In the MOSS sidebar, expand **Browser** to list Chrome and Chromium windows
inline. On desktop, pressing the browser icon in the collapsed rail opens the
same section. Each online Windows or Linux device loads independently. Each
window takes one row. Device headings appear only when several devices have
windows. Hover or long-press for the full title and device. Refresh repeats
discovery. Selecting a window opens its dedicated viewer and starts capture.
Collapse **Browser** to return to the last window
shortcut and its most recent screenshot. Takeover opens the manual input lease with
pointer, keyboard and text input. The viewer opens in observation mode.

On portrait Android and iOS screens the initial framing fills the viewer with
a centered crop. Drag to pan the crop or select full view to fit the whole
window. Desktop and landscape use the full view by default. Both modes map
input using the source window's dimensions and the same transform used to draw
the picture. The screenshot action captures the full source window through
`captureDeviceFrame` and offers a local JPEG save.

Windows and Linux browser viewers start in snapshot mode and request one
compressed native frame at a time while visible. Linux hosts with a supported
H.264 encoder also offer live video. Both modes use the existing Link routes
and target the selected native window.

Windows lists windows and captures snapshots through the same persistent
provider. Capturing a minimized window asks Windows to show it without taking
foreground focus and waits up to 1.5 seconds for it to leave the minimized
state. Input alone cannot restore it. Retry requests the same window ID.
If the window closed or was recreated, use **重新选择窗口** to refresh the
browser list on the same device, then select the replacement. Selecting a
different window clears the previous screenshot and starts in observation mode.

For cross-device diagnosis, the viewer logs time to first decoded snapshot
and capture failures under `DeviceSurface` in `client.log`. The owning gateway
logs native capture failures as `capture.failed` with the requested node and
window ID. The Windows desktop gateway writes to
`%TEMP%\operit2\<profile>\device\logs\gateway.log`.

On a Linux server without a desktop, start the gateway and Chromium in the same
private X11 session. The wrapper requires a regular user account, the full
Linux CLI distribution, Xvfb, xauth, D-Bus, Openbox and an installed Chromium.
Run it as the gateway service's user with that service's usual identity and
configuration. Stop the previous gateway for that identity before launching it
under the wrapper.

```sh
bash tools/runtime/linux/moss-browser-session.sh \
  /usr/bin/chromium /home/operit/.local/share/moss-chromium \
  /home/operit/.local/bin/operit2 gateway run
```

The wrapper starts the virtual desktop and gateway. A browser command such as
opening a URL launches Chrome on demand. The Linux Host uses the identity's
node-local `moss/browser-profile` directory or the dedicated absolute path configured
with `OPERIT_BROWSER_PROFILE`. Keep this directory local to the browser account.
Use one profile per identity. Launch the gateway and Chrome under the same
non-root account with access to the display and its Xauthority file. A service
running under a separate account can set `OPERIT_BROWSER_PATH` to a launcher
that switches to the authorized browser account.

After five minutes without a browser operation or remote browser input, the
owner sends `Browser.close` and waits for Chrome to save its profile. Listing
windows and refreshing preview cards do not extend that deadline. Opening a
page again reuses persistent cookies subject to site expiry and session policy.
The original tab handles expire with the process. A user-shared extension tab
has its own lifecycle. One-shot headless visits use isolated temporary data.

### Moss chat automation

Use `operate_moss_browser` with a Windows or Linux target for managed Chrome.
The desktop host retains the native Chromium service when Flutter registers
its workspace WebView. Navigation without a target starts a distinct managed
tab. Supply the returned `windowId` to continue the same job on that page.
Each managed batch holds the browser session lock
through navigation, input and capture. A capture with empty steps uses the
selected tab. A named tab must match a live target on its owning device.
The newest visible browser result can refresh its inline preview through
`captureDeviceFrame` with `moss-tab:<windowId>`. Earlier cards open on demand.
If the browser is busy or a frame fails, the preview keeps its last frame
and resumes polling at a slower rate. The device is marked offline only when
the route reports it unreachable. A closed tab or ended Chrome sharing
session has its own status. The saved image remains a separate shareable file. A delivered
screenshot appears at most once inline, or in the live browser card when
its target metadata is present.

For background capture use `run_now` with a browser route and `browserUrl`
set to the requested HTTP(S) URL or `current` to show the managed window.
It uses the same task permissions, cancellation and approval logic. A new
device advertises browser, UI, terminal and file support during Space sync.

The optional [Chrome extension](../apps/chrome/moss/README.md) shares one
tab when the user clicks its toolbar icon. Desktop Operit registers the
native messaging host on startup. It obtains a one-time loopback ticket
through the active identity's local gateway, scoped to the installed extension.
The side panel shows page status, activity and the last delivered screenshot.
Choose its `shared` entry from the browser list and supply
the exact `windowId` on subsequent requests. Both endpoints must run the
updated Core for inline browser previews.

On Windows, managed automation uses the startup blank page for the first
navigation. Subsequent MOSS jobs create background targets. Captures and
commands on an existing tab use its CDP session without activating the tab.
The explicit open operation activates the selected tab for a user taking over.

On the device tool route, a caller declares `acceptBrowserFrame` in the request
envelope to receive a screenshot with tab metadata. Original callers receive
the binary JPEG contract for both inspection and delivery. The owner performs
one capture and never replays the input batch to change formats.

The tool can capture a frame for a vision-capable model to inspect. Captures
requested for the user are limited to 1 MiB each, persisted in Moss's
conversation output directory, and attached to the final reply. Scheduled runs
retain those references alongside the summary. The workspace file sync policy
determines when the receiving device downloads image bytes. Both gateway and
browser owner need a version that provides the Moss browser operation.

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
Small controls and open metadata remain JSON. Raw video pixels stay native.
The [desktop helper reader](../hosts/common/device_video.rs) implements the
framing exercised by the [binary pipe tests](../tools/tests/test_device_video_pipe.py).
The Android callback provider is a separate
integration and still uses its existing JSON/base64 representation.

The fvp distribution boundary submits complete H.264 access units directly to
platform hardware decoders. Dart MPEG-TS packaging, MDK demuxing and the MDK
playback clock have been removed from live video. Native input queues include
unresolved decoder output in their limits and request a replacement key frame
after overload. Windows converts decoded NV12 directly into its shared Flutter
texture; Android/OpenHarmony use decoder Surfaces, Apple retains native pixel
buffers, and Linux imports VAAPI surfaces for rendering. The browser uses
WebCodecs and canvas. The [native decoder](../apps/flutter/thirdparty/fvp/lib/src/live_decoder.cpp)
and [queue tests](../tools/tests/fixtures/live_decoder_queue_test.cpp)
show where the receiver accepts and retires access units.

Maximum width reopens the session. FPS and bitrate budgets apply live to capture
pacing and the encoder. Independent retirement feedback releases the sender window.
Android thermal status also limits FPS. The viewer exposes the
capture budgets in its menu, including requests up to 120 FPS and 50 Mbps.
These are requested limits, not measured throughput. The viewer defaults to
60 FPS, 2560-pixel maximum width and 12 Mbps, and clamps requests to the owning
device's advertised limit. The width menu supports up to 3840 pixels. macOS
advertises up to 120 FPS; its ScreenCaptureKit source follows opening and live
feedback budgets, using a 0.9/FPS interval for WindowServer clock tolerance.
The encoder paces output at the requested budget, further bounded by H.264 level
5.2's macroblock rate at the negotiated output resolution. Source refresh rate,
scene complexity, hardware, network and receiver display still limit actual FPS.
Hardware selection failures remain explicit errors.

macOS negotiates video dimensions in Retina physical pixels while preserving
logical `sourceWidth/sourceHeight` for input. ScreenCaptureKit produces NV12 at
the encoder dimensions; a matching single surface goes directly to VideoToolbox,
retaining its CMSampleBuffer until the encode callback. Metal composition is a
fallback for geometry that needs it. Capture, composition and AVC color metadata
use BT.709. Apple Silicon prefers low-latency rate control with a standard hardware
session fallback; frame reordering remains disabled. Compressed AVCC NALs are
copied directly into the final Annex-B access unit without per-NAL temporary Data.
See the [macOS capture implementation](../hosts/macos/src/WindowPreview.swift)
and [geometry tests](../tools/tests/test_macos_surface_geometry.py) for the crop and
surface requirements. IPC and network transport still copy compressed bytes.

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
| macOS 12.3+ | ScreenCaptureKit NV12 surfaces directly into hardware-required VideoToolbox AVC; Metal/CoreImage composition when geometry requires it | A separate native Quartz worker owns physical keys, pointer, scrolling and Unicode insertion. Viewing requires Screen Recording; control requires Accessibility. Remote screen/window control does not send Apple Events. Native compilation and local hardware encode/decode have been verified; full cross-device interaction and signed-distribution authorization still need acceptance testing. |
| Linux/X11 | Native MIT-SHM/XComposite to bounded GStreamer appsrc; VA/NVIDIA GPU conversion and AVC encode | Bundled native provider and plugins; XTest keyboard/pointer activates the selected native window. X11 pixels cross CPU memory and are not zero-copy. Real X11/AT-SPI checks cover discovery, stills, text, input and preview EOF. GPU video remains unverified on real hardware. |
| Linux/Wayland | Authorized desktop portal / PipeWire into the native hardware pipeline | Capture and input share one portal-selected node and logical coordinate mapping. Media caps permit negotiated DMA-BUF input; zero-copy interoperability and actual compositor behavior require hardware validation. |
| Android 11+ | One authorized MediaProjection VirtualDisplay, EGL GPU fan-out to a hardware AVC Surface encoder; AI snapshots read pixels only on demand. Hosted displays have a separate native mirror consumer on Android 12+. | Authorized shell/Root uses exact-display native input and advertises physical keyboard injection; the ordinary app capability uses accessibility touch/navigation. Shell automation integration has source checks only. Qualcomm capture/decode and exact hosted-display mirror tested on Android 14. Rotation lifecycle still requires device validation. |
| iOS / OpenHarmony / Web | No system UI Host is currently registered | These platforms can view/control a connected supported owner through the generated route. Device-wide control as an owner still requires an authorized native provider; missing capabilities report an error. |

Android companion protocol 4 / version 2.0.8 includes the surface operations and
separate capture/input queues. The app checks that exact companion interface;
install/update it through the existing UI automation grant action.

### macOS authorization and input

In Settings → Tools → Host authorization, grant **Screen Recording** to view this
Mac and **Accessibility / Remote Control** to take control. These are optional
grants and refresh when returning from System Settings. Follow macOS's restart
instruction after changing Screen Recording. System input requires the
unrestricted desktop distribution; the sandbox distribution marks control and
Apple Events authorization unavailable. **Application UI Automation** is a separate
System Events grant used by AI accessibility tools, rather than remote input.
An explicit automation grant first launches System Events without activating
it, then requests Apple Event consent off the UI thread. Apple's permission API
returns `procNotFound` (-600) for a stopped target, which is a startup condition,
not a user denial. Startup races have bounded retries. Passive permission
snapshots do not launch the target or request consent. Pending grants are
coalesced in native code and their UI actions remain disabled across refreshes.

Display discovery uses CoreGraphics without a capture prompt. Window discovery
uses native AX identities without System Events; before Accessibility is granted,
the inventory still includes displays and omits inaccessible window targets.
Both native capture and input resolve the same process/window hash identity.
Input checks Accessibility and event-posting permission before granting the
manual lease and before every active batch. Missing permission ends the input
stream with a Settings instruction while video can continue.

The native input worker constructs Quartz events directly, including physical
modifier transitions, right/middle dragging and pixel scrolling. Committed text
uses bounded UTF-16 event strings that retain surrogate pairs; it does not change
the clipboard or require Automation. Semantic input stays within the stream's
locked display/window, including secondary-display origins. Invalid coordinates,
closed/minimized windows and focus denial remain explicit errors. Any input
failure releases held keys/buttons; cleanup uses remembered physical coordinates
and works after the source disconnects. Host shutdown closes the worker's stdin
and waits for cleanup before using forced termination as a timeout fallback.

## Verification

`python3 -m unittest discover -s tools/tests -p test_macos_surface_geometry.py -v`
checks the production ScreenCaptureKit crop and renders all four screen quadrants.
It also covers Retina physical-pixel negotiation, direct NV12 eligibility and
malformed/truncated length-prefixed NAL boundaries.
ScreenCaptureKit content rectangles use points; the crop multiplies by the
frame's scale factor before converting to CoreImage coordinates. The content
scale is already included in the rectangle. A Retina hardware check reproduced
the previous upper-left-only capture with a 1470×956 buffer and a 735×478 content
rectangle; the corrected crop preserved all four quadrants at output widths 640
and 1470. A local hardware H.264 encode/decode check also preserved all quadrants.
The Retina video path now outputs 2560×1664 for a requested width of 2560 on this
1470×956-point display, rather than capping at 1470 pixels. A subsequent local
NV12 run recorded 610 direct submissions, zero composition passes and about
60 FPS at that larger resolution. These counters describe the raw GPU path,
not compressed IPC/network copies or end-to-end receiver throughput.
With a changing center patch, the former fixed-30-FPS implementation delivered
297 encoded frames in 10.016 seconds (29.65 FPS). A high-rate capture diagnostic
delivered 601 frames in 10.015 seconds (60.01 FPS) on a source screen reporting
60Hz. Real 120 FPS source capture requires validation on a 120Hz source. These
short, simple-scene checks do not establish complex-scene throughput, receiver
display FPS or network latency.
The integrated implementation also passed live 120→15→60→120 FPS budget changes
within one hardware-video session: five-second windows delivered approximately
60.3, 15.4, 59.7 and 60.3 encoded FPS on the same 60Hz source (including boundary
frames during rate changes). The capture configuration changed with each budget;
the four-quadrant frame remained intact after hardware encode/decode.

`python3 -m unittest discover -s tools/tests -p test_macos_surface_input.py -v`
compiles the production macOS input and permission sources and inspects real
Quartz event objects through an injected sink, without posting to the desktop.
It covers denied/revoked grants, display origins, right-button dragging,
modifier cleanup, Unicode/emoji, scrolling, semantic taps, bounds and disconnected
cleanup. macOS Host tests in `hosts/macos/tests/surface_control.rs` cover the
separate native input channel, exclusive leases, failed acquisition and worker
EOF cleanup. These checks complement, rather than replace, signed-App and
cross-device acceptance.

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
