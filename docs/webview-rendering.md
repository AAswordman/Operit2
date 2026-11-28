# WebView rendering and zoom

The Flutter application supports Android, iOS, macOS, Windows, Linux, OHOS and
Web. Application zoom and each browser's page zoom remain independent. Visually,
content is scaled by their product; returning application zoom to 1x must not
reset the browser's selected page zoom.

## Rendering strategy

`WebViewScaleScope` supplies application zoom without changing the host DPR.
`PlatformWebViewController.requiresNativeApplicationZoom` selects the strategy
by backend capability, not by a macOS-only branch in the shared widget.

| Backend | Application zoom | Page zoom | Input mapping |
| --- | --- | --- | --- |
| macOS / WKWebView | Unscaled native viewport + native content zoom | WKWebView pageZoom | AppKit uses a translation-only native frame |
| Linux / WebKitGTK | Unscaled native viewport + native content zoom | WebKitGTK zoom level | GTK receives a translation-only frame; no unsupported scale hiding |
| iOS / WKWebView | Flutter/UIKit composition | WKWebView pageZoom | Existing UIKit platform-view mapping |
| Android / WebView | Flutter platform-view composition | Existing WebView zoom API | Existing platform-view input mapping |
| Windows / WebView2 | Flutter/native composition | WebView2 zoom factor | Pointer forwarding uses Flutter-local coordinates |
| OHOS / ArkWeb | Flutter/OHOS platform-view composition | Main-frame CSS zoom via a per-engine bridge | Existing platform-view input mapping |
| Web / iframe | Flutter/DOM composition | Clipped, inversely sized and scaled iframe | Browser DOM transforms map pointer input, including cross-origin frames |

Native-overlay backends cancel the application paint scale around the viewport,
lay out the viewport at its displayed size, and send
`applicationZoom * pageZoom` to the native page API. `NativeWebViewZoom` retains
both factors, validates input and serializes native updates. The same widget
structure is retained at every scale to avoid recreating the platform view.

Composited backends retain application paint scaling. Sending the application
factor to their page APIs as well would scale content twice, so their capability
flag stays false. The iframe page-zoom implementation does not inspect its
embedded document and works with cross-origin content and JavaScript disabled.

Older ArkWeb SDKs lack an absolute native browser-zoom API. The OHOS page-zoom
bridge therefore uses page-wide CSS zoom with the application's JavaScript-enabled
browser. It retains a main-frame document-start script separately from user
scripts, applies zoom to the current document, and restores preexisting inline
root zoom when reset. Application zoom itself does not require page JavaScript.

## JavaScript completion values

`runJavaScriptReturningResult` and Compose DSL `evaluateJavascript` return Dart
`null` for JavaScript `null`, `undefined` and void-function completions. Plugins
can issue canvas updates and camera commands without appending a dummy value.
The Apple host normalizes `FWFEvaluateJavaScriptError` only when its native
`NSError` has domain `WKErrorDomain` and code
`WKErrorCode.javaScriptResultTypeIsUnsupported`. WebKit uses that code for native
completion values it cannot represent, including null/undefined on affected
versions. Both iOS and macOS use the same normalization for calls with and
without a result. The original script executes once, unchanged, through the
native evaluator; page-owned `eval` and CSP do not participate in this path.
JavaScript execution errors, other native errors and JSON serialization failures
continue to reject the call.

From `apps/flutter/app`:

```powershell
fvm flutter test --no-pub ../thirdparty/webview_flutter_wkwebview/test/javascript_result_test.dart
```

## Android legacy WebView scripts

Android checks the active provider's `DOCUMENT_START_SCRIPT` capability when
registering a user script. Supported providers use AndroidX document-start
registration. Providers without it (including affected vendor WebViews) retain
the same removable script handles and inject with `evaluateJavascript` at page
start, commit and completion. Scripts execute once per document in registration
order; reloads get fresh document state. Removing scripts, destroying a view or
detaching the engine releases the corresponding registrations.

Lifecycle injection cannot guarantee execution before the page's own first
script, and targets the main frame. Pages that need host interfaces should wait
for `operitComposeDslInterfacesReady` when the interface is not yet present.
The Compose bridge queues calls while its native channel is unavailable. The
host's existing lifecycle interface refresh drains queued calls when the channel
is available, without polling or introducing a bridge timeout. Reinstalling
interface descriptors preserves the existing transport and pending calls.

## Windows composition

WebView2 supplies a composition visual directly to the Windows engine. Flutter
platform-view layers determine placement, transforms, clipping and paint order.
Backing stores use premultiplied-alpha DXGI swapchains. Native browser display
uses composition visuals, without a Flutter Texture or continuous screen capture.

ANGLE preserves framebuffer orientation. DirectComposition appends layers with
`AddVisual(visual, FALSE, nullptr)` in Flutter's back-to-front paint order. Flutter
dialogs and modal barriers must cover the browser and intercept pointer input.

The SDK version is pinned in [`.fvmrc`](../apps/flutter/app/.fvmrc). Run SDK and
application commands from `apps/flutter/app`:

```powershell
fvm install --skip-pub-get
fvm flutter precache --windows
fvm flutter pub get
fvm flutter run -d windows
```

## iOS geometry

The iOS backend uses `OperitSafeWebView` to validate finite frame and bounds
values before UIKit layout. Invalid geometry disables the affected native view;
`CALayerInvalidGeometry` is isolated at the Objective-C boundary and reported
once through the existing navigation-error channel after the layout call ends.
The failed view is no longer laid out or reused.

## Embedded Compose pages

Compose page identity uses its execution context and explicit key, controller key
or retained node address. HTML and URL contents do not participate in the Flutter
key. Size, callback, theme and surrounding DSL updates retain the existing
`ComposeDslWebView` state, `WebViewWidget` and controller. Only changes to normalized
document inputs navigate that controller. Document comparison uses fields and
header-map equality, without serializing a potentially large HTML document as a
cache key.

Pages embedded inside a vertical Flutter scrollable install the shared
document-start scroll bridge. The browser keeps taps, selection, horizontal input,
pinch zoom and its internal scrolling. Wheel and single-touch input inspect the
hit element's DOM scroll ancestors and report only vertical movement outside their
available range. Flutter applies that movement to the enclosing scroll position;
wheel input uses the existing chained-scroll coordinator, including reversed
lists. CSS viewport coordinates are scaled to the Flutter viewport. Boundary
input is a one-way channel notification, so it creates no action RPC, Compose
transaction or widget rebuild. Wheel notifications are coalesced per display
frame and the listener installs once per document.

OpenUI keeps one React root through stream revisions. Its host allows one program
publication in flight and sends the newest revision next. Browser rendering is
coalesced per frame; duplicate revisions, unchanged brightness and unchanged
diagnostics do not trigger extra renders or DOM writes. These checks preserve
interactive fields while new content is produced. Native gesture composition
still requires acceptance on each device; cross-origin iframe documents that
cannot run the host bridge cannot report their DOM scroll boundaries.

## Embedded page checks

From the repository root:

```powershell
node --test tools/tests/compose_webview_scroll.browser.mjs tools/tests/compose_dsl_webview_bridge.test.mjs
pnpm --dir plugins/packages/external/openui check
pnpm --dir plugins/packages/external/openui test
```

From `apps/flutter/app`:

```powershell
fvm flutter test test/compose_webview_theme_test.dart test/chained_scroll_controller_test.dart test/compose_dsl_webview_bridge_runtime_test.dart test/compose_dsl_program_lifecycle_test.dart test/xml_render_registry_refresh_test.dart
```

## Maintenance checks

From `apps/flutter/app`:

```powershell
fvm flutter test test/application_zoom_webview_test.dart test/windows_native_composition_test.dart
fvm flutter test test/webview_zoom_browser_test.dart --platform chrome
```

[`windows_native_composition_probe.dart`](../apps/flutter/app/tool/windows_native_composition_probe.dart)
is a separate acceptance fixture for clipping, ordering, dialogs and pointer
routing. [`webview_zoom.test.mjs`](../tools/tests/webview_zoom.test.mjs) checks
script and channel contracts. Native rendering, IME and gesture behavior must be
checked on the corresponding devices after engine or SDK changes.
