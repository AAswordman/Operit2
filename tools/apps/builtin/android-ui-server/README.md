# Android native window payload

This module is an **uninstalled app_process payload**. Its APK is a DEX archive,
embedded as `companions/operit-ui-server.jar` by the main Android build. It has
no installed services, activities or providers. Do not install this APK.

The Android owner reuses `AndroidPrivilegedCommandExecutor`, including saved Root
execution settings and the direct Shizuku process API. It uploads the archive
in bounded chunks directly into a unique `/data/local/tmp/operit-ui-<nonce>`
directory. No external-storage staging or storage permission is needed. The
archive is read-only before app_process opens it. Root deployments transfer
directory ownership to UID/GID 2000. The launcher selects app_process32/64 to
match the main application's native library ABI.

Shizuku command children already use the terminal Host's shell identity boundary.
For Root, the payload loads the main application's existing native bridge and
calls that same identity implementation and re-execs app_process before
initializing Android or Binder, replacing all threads of the Root-started VM:
shell supplementary groups, GID 2000, UID 2000 and the existing SELinux identity
handling. The server verifies its final UID/GID. It does not invoke another su
implementation or depend on the installed accessibility companion to bootstrap.

`ShellContext` initializes ActivityThread, configuration, application metadata and
instrumentation for the uninstalled process. The bootstrap sets the native process
name and matching application/bind metadata before creating Views, so framework
and accessibility integrations can read a valid process identity. Calls use the shell package and UID.
The ActivityManager shell entry points launch apps and hand off Binder without
presenting an unregistered application-thread token to system_server.

Android 15 requires a registered application process when opening an IWindowSession.
The existing Android owner supplies its window-session Binder during attach. On
Android 11, the system checks the calling UID for overlay permission on every window
addition, so the owner forwards its live UI server's window calls through that session.
The payload owns every View, Surface, input receiver and rendering operation. Window
app-op attribution uses the verified owner's package and existing overlay permission.
Display creation, application launch and input injection still use shell UID 2000.
The native chrome has no autofill or content-capture service: those features belong
to the hosted application's own process and do not apply to the window controls.
The delegated session gives each window's native input channel directly to
`WindowInputReceiver` in the tmp process. ViewRoot owns drawing and layout, while
the receiver dispatches native touch, scroll and key events to the same View tree
and acknowledges each event. Pointer batches follow Choreographer frames. A close
action finishes its current input event before releasing the channel. This avoids
application-only ViewRoot gesture integrations that require a process registered
with ActivityManager. It uses Android's input-channel contract, with no vendor
fields or replacement gesture implementations. The small framework declarations
are compile-only and are not packaged into the DEX payload.

The platform's zygote shared-library preload initializes rendering libraries,
including the running ROM's own extensions. The actual window service supplies
animator scale without requiring zygote application shared memory. Full-display
bounds and public maximum-window metrics determine bars and cutouts; no hidden
InsetsState calculation signature is assumed.
The shell bootstrap has a local `BlockedPrivateApi` lint suppression because its
zygote preload runs in an uninstalled `app_process` payload as shell, outside
installed applications' hidden-API enforcement. Release lint remains enabled.

System fonts are initialized before any View is measured. Android 15's standalone
shell process initializes the font map from the platform's legacy font configuration,
whose access is permitted by shell SELinux policy.

The nonce-bound, package-targeted Binder handoff goes to a temporary receiver in
the Android owner. It requires the sender's DUMP permission. The endpoint checks
the launching application's UID and attaches its Binder owner token. Owner death
or explicit release destroys every window/display, quits the process and removes
the deployment files. An unattached server exits after 15 seconds. A lost server
never receives old sessions through a replacement connection.

Each application has its own `DisplayWindow` and opaque UUID window identity.
Repeated launches of an app use its existing display. The server owns the handles,
SurfaceView, VirtualDisplay and input injection. Each VirtualDisplay owns a permanent
PRIVATE GPU buffer consumer. Buffers are acquired and released without reading
pixels on the CPU. On Android 12 and 12L the fixed-size SurfaceView receives a
non-secure projection of the hosted display's logical layer stack. This uses the
same source as still capture, since a WindowManager mirror can show a black
preview even when application frames are present. Other versions parent a
WindowManager display-layer mirror under the SurfaceView. Destroying or hiding
the preview removes only its projection or mirror. The application's
display output, tasks, snapshots and input remain available. Private Binder protocol 4 also accepts one native
video consumer Surface for an exact hosted display. DisplayManager mirrors that
display to the consumer without replacing the permanent GPU output. The
Android Host owns EGL scaling and the hardware codec; Binder carries the native
Surface handle, not encoded video packets or screenshots. Detach releases only
the mirror, preserving the source display/tasks. WindowManager recording is not
enabled for this DisplayManager mirror because it requires its own recording
session. Drag the top handle
to move the rounded card, or tap its slim, light grip to open Minimize, Fullscreen,
Back and Close. Fullscreen moves the display's existing task stacks onto the
physical primary display before closing the floating window, preserving the
current task instead of starting a new instance. Both lower corners resize the
content proportionally. Resizing can continue below the normal 184dp width;
Up to 32dp of further inward resize triggers docking at the top right. Restoring that
preview returns to the normal minimum size. Geometry updates are coalesced once
per display frame, and the buffer-space corner radius is corrected after the
SurfaceView's own pre-draw update in the same draw transaction. The virtual display uses a 2:3
resolution fitted to the device's pixel dimensions. Minimize animates the live Surface
into a preview below the system bars near the top-right edge. Tapping that
preview restores the previous bounds, with the same display and window ID. MotionEvent copies
retain all pointers, history and axes and transform coordinates into that exact
display. Trusted displays use a local IME.

## Shell automation

The Android Host selects the already-authorized Shizuku/Root provider before
dispatch. Without that authorization, the separate companion capability remains
available. A privileged failure propagates; it never retries through the companion.
A manual-control lease pins its provider through input release. Overlay permission
is needed to create floating windows, not to start the automation endpoint.

UI semantics connect lazily on a worker Looper using UiAutomation and
FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES. This uses Android's system accessibility
subsystem but does not register an installed AccessibilityService or require a
user-enabled companion. Existing accessibility services remain active. Password
text stays masked. Display-wide native input and snapshots do not open that
semantic connection. Android framework/security restrictions still apply.

UI requests, native windows, remote video and manual control share a wake lock
when the primary display needs waking. The display wakes visibly. Each ordinary
request has its own lease, released after its response on both success and failure;
AI pauses and explicit completion are not needed to release it. Native windows,
remote video and manual control retain their separate session leases. The last
owner releases the lock and Android manages the screen timeout. Display-state
notifications advance pending requests only, so idle sessions do not wake the
screen again when the user turns it off. Display transitions use
Looper callbacks rather than blocking the window thread. Power checks inspect the
primary display itself because an awake virtual display group can make the global
PowerManager report interactive while the primary group is asleep. An insecure
keyguard is dismissed through WindowManager; secure keyguards retain normal Android
authentication and secure-window capture restrictions.

Private Binder protocol 4 appends executeAutomation to the existing endpoint;
large trees and still snapshots travel through a pipe. Separate snapshot and input
workers keep encoding off the native window Looper and input queue. Android 14+
snapshots use WindowManager captureDisplay. On Android 12/12L, whole-display
requests for a hosted window with a live preview copy its fixed-size Surface
using PixelCopy. This avoids creating and destroying another compositor display
on every snapshot. The copy excludes the physical screen and window controls.
A new Surface may have no queued buffer yet. The server waits asynchronously
for its first frame within the same two-second deadline. A detached Surface or
other copy error invalidates the read. Requests made while the
preview is absent still work through the independent display output.
For other snapshots Android 11-13 project the selected
display's layer stack into a temporary non-secure ImageReader in logical screen
coordinates. SurfaceFlinger on Android 11 and 12 rejects captureLayers on a
detached mirror. A frame callback or a two-second deadline releases the projection
and reader. Still images are cropped and encoded on the capture worker. Remote
video continues using its hardware encoder and Surface transport.

Display capture resolves its argument and listener classes from the running
IWindowManager method signature. This follows framework class moves such as
ScreenCapture to ScreenCaptureInternal on Android 17 without hardcoding nested
class paths. The listener factory must belong to the same capture class, and
an unavailable or ambiguous contract is reported as an error. On a PLK110 running
Android 17/API 37, the rebuilt payload returned a 1272x2772 PNG screenshot and a
720x1569 JPEG snapshot through the production Binder endpoint on 2026-12-01.
Window listing and the test owner's UI tree also passed. This device check does
not cover other Android releases or the main application's Root/Shizuku deployment.

Source contracts and parser checks cover this integration. Root/Shizuku startup,
OEM framework compatibility, text focus and end-to-end latency need validation
with a newly built payload. No detection or speed guarantee follows from provider
selection alone.

## Existing public interfaces

With existing Shizuku or Root authorization, Android `start_app` / the UI package's
`app_launch` starts the app in this native window. With ordinary app authorization,
the existing Android activity launch remains its separate capability. A failed
privileged launch is an error. Automation never prompts for permissions or tries
another transport after a failed command.

Privileged launch confirms that the application exposes a system UI window on
the requested display through the shell-owned UiAutomation connection. No companion
installation or user-enabled AccessibilityService is required. Activity launch
acceptance alone is not reported as success; display rejection/redirection and
unavailable system UI semantics are errors.

The Android owner reports system-operation failures with the operation name,
exception types and cause chain, and logs the full stack trace under
`OwnerSystemCapabilityChannel`. When investigating a `start_app` failure, collect
that tag together with `OperitUiServer`. An older client's
`PlatformException(OWNER_SYSTEM_OPERATION_ERROR, null, null, null)` means the
exception message was empty and its type and causes were omitted; that text alone
does not identify the launch failure.

`list_windows` exposes native windows through the existing shared schema.
`focus_window(window_id)` selects the hosted application's original virtual display
without restoring or raising its preview. Minimizing or resizing the preview does
not disable trees, screenshots, gestures or keys on that display. Repeated app
launches preserve the preview's current size and minimized state. Only explicit
human interaction with the preview restores it. `get_page_info`
uses shell-owned UiAutomation and streams its complete tree through a private
ParcelFileDescriptor pipe. The same server handles native InputManager touch,
mouse hover, button/drag, wheel and physical-key events on the exact display. Subsequent input follows the selected window. The
Android Host alone translates the opaque session ID to an internal display ID;
the common Rust/Dart/JS contracts have no virtual-window operation or transport
parameter. Closed IDs fail. Minimized sessions remain discoverable and can be
restored with the same window ID.

Completion passes the shared `close_windows` flag to the Android Host. It clears
selection and releases every hosted display and floating surface, including a
launched screen that was never selected. The native server's protocol version 4
retains `close_windows`; it closes its current windows synchronously and remains
available for the next launch. This cleanup does not require a live accessibility
companion connection. `complete_ui_operation` waits for cleanup after the last
active chat finishes, and propagates native failures so cleanup can be retried.

Window metadata bounds describe the physical floating content area for the
existing indicator. Tree bounds and automation coordinates belong to the native
virtual display, independent of the floating window's scale. The server scales
human touch input; privileged native input targets the same display explicitly.
This payload requires Android 11/API 30 or newer for multi-display accessibility
and input routing. Native focus/flags and IME setup use the Android release's API.
Android 12+ enforces `ADD_TRUSTED_DISPLAY`. The UI server checks its shell UID's
permission before requesting a trusted display, separate power group or local IME.
On devices without that grant, hosted applications run on a public, own-content-only
display using the system's default power and IME policies. Android may show the
keyboard on the primary screen. Window creation, launch and input failures are
reported directly. The server always runs as shell.

## Device verification

On Android 12/12L compare a static, non-sensitive browser page in the expanded,
docked and restored preview against a snapshot of that hosted display. Wait for
the page to finish loading. Sample inside the card, excluding handles and rounded
corners. Also recreate the preview Surface and close the window with its Surface
still attached. A solid-color test overlay alone does not cover app content.

Build the normal main application, grant UI automation in the existing onboarding
flow, and authorize either Shizuku or Root. Test each authorization separately.
On Root, verify the server process UID/GID are 2000. Start two apps using the
existing launch tool and select each from `list_windows`. Read trees, tap, type,
swipe and send Back; verify the physical display and the other session receive
no input. Drag/resize and exercise multi-touch and local IME in each window.
Continue resizing inward past the minimum from each corner and verify top-right
docking, stable opposite-corner positioning and restoration. Tap Fullscreen and
verify the same task and page appear on display 0 before its old window ID closes.
Minimize, select through `focus_window` and continue trees, screenshots, gestures
and keys while the preview stays minimized; relaunch the same app and verify the
preview still stays minimized. Restore by tapping the preview, then close and
verify its old ID fails. Stop an app through the existing tool. Release/kill the Android owner and
verify its server, tasks and tmp directory disappear. Inspect the packaged archive
for `classes.dex` and run on Android 11 and a current Android release.

Repository contract checks validate packaging and identity/interface boundaries;
they do not replace these device checks.

After building the normal window payload and installing the existing test owner,
`tools/tests/run_android_window_smoke.py --sdk <Android SDK> --display-power`
compiles an isolated regression against the current production Java sources.
Start with the phone asleep. The default test does not issue a preparatory wake
command. `--start-awake` explicitly wakes the phone to check that beginning automation
while bright preserves that state. The tests check SurfaceFlinger's sampled physical power mode,
nonblank primary snapshots and remote-video mirror pixels, real primary and headless taps delivered to the test
activity without a physical preview, independent video/manual leases, another
system sleep, and final power restoration. It writes evidence to
`core/target/android-display-power-smoke/{awake,asleep}/evidence.json`, with captured
screenshots alongside it, and does not replace Operit. Sampled power checks cannot
prove the absence of a brief physical flash during wake or power restoration.

`tools/tests/run_android_window_smoke.py --sdk <Android SDK>` builds a small
debug-only test owner, signed with the normal Android debug keystore. Install the
test owner and grant its overlay permission; no accessibility companion is needed. `--start-server` pushes the actual production payload to tmp and starts
it as the ADB shell. `--verify` exercises the production window and shell automation
protocols, captures screenshots and saves evidence under
`tools/release/work/android-window-smoke/`. The fixture currently targets an Android
15 emulator with Google Clock and Files, a 1080x2400 display and density 420. This
checks shell-owned native windows separately from the main application's deployment
and Root/Shizuku consent. Android security screens can hide application overlays,
including overlays presenting a sensitive activity on another display.
