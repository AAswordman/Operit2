# Linux native device surfaces

Linux desktop capture, remote input and accessibility use the bundled C++
`operit-linux-ui-provider`. The Rust `LinuxUiAutomationHost` owns one process and
one authorization lifetime for all viewers. Windows, Android and macOS keep
their existing providers. No Sunshine or RustDesk source code is linked into
this implementation.

## Native paths

- X11 discovery reads EWMH client identities and XRandR monitor identities.
  It does not initialize AT-SPI. Accessible automation windows retain their
  process-qualified AT-SPI IDs; remote window targets use `x11:<client XID>`.
- X11 capture owns an automatic XComposite redirect and a named pixmap for
  the exact selected client. MIT-SHM reads the pixels, followed by one copy into
  a bounded native GstBuffer. This is CPU readback, not zero-copy GPU capture.
- Native GTK viewing cards retain rounded clipping, shadow, dragging, size and
  docking controls. Their stdin lifetime releases the viewing surface; resizing
  or closing the card does not resize or close the original source.
- Wayland uses the system's RemoteDesktop and ScreenCast portal interfaces in
  the same session. The selected PipeWire node authorizes all still/video
  consumers and absolute pointer input. The portal's logical source dimensions
  are kept separately from negotiated physical pixel dimensions for input mapping.
  The portal backend must expose logical size and grant keyboard and pointer
  access. The user can select a monitor or window in the OS dialog.
- H.264 uses a hardware encoder registered by the native device probes:
  GStreamer VA or NVIDIA NVCodec. Encoder selection is deterministic; initialization
  and capture errors propagate. No software encoder is substituted.
- The PipeWire rate filter preserves negotiated memory features, permitting
  DMA-BUF where the source, converter and GPU support it. This does not establish
  zero-copy interoperability or a measured performance improvement.
- Video has at most three unretired packets per viewer. Native input, command
  replies and video delivery use separate dispatch paths. Epoch changes reject
  output from an earlier capture generation and require a new key frame.
- Unicode insertion and complete accessibility trees use the native libatspi
  API. The desktop supplies its normal AT-SPI bus/service; no Python bindings
  are involved. User editing preserves text outside the focused selection.

## Distribution

`tools/build_scripts/linux_ui_runtime.py` copies the native executable, an
explicit media plugin set, PipeWire SPA support, transitive ELF dependencies,
version manifest and distributor license notices into `operit-linux-ui/`.
The Flutter CMake install and standalone CLI packaging both invoke it. The CLI
installer, updater and uninstaller include this directory. Cross-architecture
packages build the native provider inside an architecture-specific container;
the runtime packager rejects accidental host/target architecture mixing.

The provider resolves this exact runtime beside the application executable.
It uses a private library/plugin search path. Missing packaged assets fail
packaging or report an incomplete installation; the provider does not select
the user's Python or media installation. The GPU driver, display server,
compositor, desktop portal and desktop accessibility service remain OS-owned.

Build dependencies include a C++17 compiler, CMake, nlohmann/json development
headers, GTK 3, AT-SPI, X11/Xext/XComposite/XRandR/XTest, GStreamer 1.22+ development
libraries, PipeWire SPA metadata and the VA/NVCodec/PipeWire media plugins.
These are **builder** dependencies, not an end-user installation checklist.
Build the release on the supported oldest glibc baseline. The runtime's copied
libraries retain that baseline; a musl CLI does not make this glibc helper
independent of the release baseline.

## Verification

`tools/tests/test_linux_native_ui.py --binary <native-provider>` runs real GTK
fixtures in a private D-Bus/Xvfb/XComposite session with xcompmgr. It exercises
capabilities with an empty PATH, native accessibility and Unicode editing,
source-local XTest input, selected-window JPEG/PNG capture behind an occluder,
and preview EOF cleanup. The same checks can target the packaged executable.
`test_device_video_pipe.py` exercises the actual C++ ODV2 writer with fragmented
reads, full-width integer metadata and binary payloads.

The Rust Host can be checked independently of the local inference build by
including `ui_native.rs` and `ui_provider.rs` in a small check crate depending on
`operit-host-api`, `serde_json` and `uuid`.

Real GNOME/KDE/wlroots authorization, physical/logical scaling, VA/NVIDIA video
capture/encoding and end-to-end Flutter playback require desktop/GPU validation.
The Xvfb and protocol tests do not establish a frame rate or latency result.
