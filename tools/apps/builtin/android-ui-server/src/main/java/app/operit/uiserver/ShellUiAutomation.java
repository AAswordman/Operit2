package app.operit.uiserver;

import android.accessibilityservice.AccessibilityServiceInfo;
import android.app.UiAutomation;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.hardware.HardwareBuffer;
import android.hardware.display.DisplayManager;
import android.media.Image;
import android.media.ImageReader;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Base64;
import android.util.SparseArray;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.InputDevice;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.PixelCopy;
import android.view.Surface;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityWindowInfo;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.function.BiConsumer;
import android.view.accessibility.AccessibilityEvent;
import org.json.JSONArray;
import org.json.JSONObject;

/** Owns shell UI introspection and native input without installing an AccessibilityService. */
final class ShellUiAutomation implements AutoCloseable {
    private final Context context;
    private final DisplayInput input;
    private final HandlerThread callbacks = new HandlerThread("operit-ui-events");
    private final Map<Integer, Long> heldKeys = new LinkedHashMap<>();
    private UiAutomation automation;
    private Exception semanticFailure;
    private volatile boolean stopping;
    // Accessed only on the capture worker. Allocate one preview bitmap at a time.
    private CompletableFuture<Void> previewTail = CompletableFuture.completedFuture(null);
    private final Map<String, VideoSource> videoSources = new LinkedHashMap<>();
    private int pointerDisplay, pointerButtons;
    private long pointerDown;
    private float pointerX, pointerY;
    private int keyboardDisplay;

    /** Reuses the UI server's exact-display injector and defers semantic connection until needed. */
    ShellUiAutomation(Context context, DisplayInput input) {
        this.context = context;
        this.input = input;
    }

    /** Connects off the main Looper while preserving the user's existing accessibility services. */
    private synchronized UiAutomation semantic() throws Exception {
        if (stopping) throw new IllegalStateException("Android UI server is stopping");
        if (automation != null) return automation;
        if (semanticFailure != null) throw new IllegalStateException("The shell UI connection failed; restart the UI server", semanticFailure);
        UiAutomation created = null;
        try {
            callbacks.start();
            Class<?> connectionType = Class.forName("android.app.IUiAutomationConnection");
            Object connection = Class.forName("android.app.UiAutomationConnection").getConstructor().newInstance();
            created = (UiAutomation) UiAutomation.class
                    .getConstructor(Looper.class, connectionType).newInstance(callbacks.getLooper(), connection);
            UiAutomation.class.getMethod("connect", int.class).invoke(created,
                    UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES);
            AccessibilityServiceInfo info = created.getServiceInfo();
            info.flags |= AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS
                    | AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
                    | AccessibilityServiceInfo.FLAG_INCLUDE_NOT_IMPORTANT_VIEWS;
            CountDownLatch windowsReady = new CountDownLatch(1);
            created.setOnAccessibilityEventListener(event -> {
                if (event.getEventType() == AccessibilityEvent.TYPE_WINDOWS_CHANGED) windowsReady.countDown();
            });
            try {
                created.setServiceInfo(info);
                // Window snapshots can already be available without a new TYPE_WINDOWS_CHANGED event.
                if (!hasWindows(created)) windowsReady.await(5, TimeUnit.SECONDS);
            } finally { created.setOnAccessibilityEventListener(null); }
            automation = created;
            return created;
        } catch (Exception error) {
            semanticFailure = error;
            if (created != null) try { destroy(created); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
            callbacks.quitSafely();
            throw error;
        }
    }

    /** Checks the actual initial snapshot and releases every temporary framework window handle. */
    private static boolean hasWindows(UiAutomation connection) {
        SparseArray<List<AccessibilityWindowInfo>> displays = connection.getWindowsOnAllDisplays();
        boolean present = false;
        for (int i = 0; i < displays.size(); i++) {
            for (AccessibilityWindowInfo window : displays.valueAt(i)) {
                present = true;
                window.recycle();
            }
        }
        return present;
    }

    /** Dispatches the existing Host operations, keeping native injection independent of semantic reads. */
    JSONObject execute(JSONObject request) throws Exception {
        if (stopping) throw new IllegalStateException("Android UI server is stopping");
        String operation = request.getString("operation");
        JSONObject parameters = request.getJSONObject("parameters");
        if (operation.equals("check_surface_video")) { checkVideoSurface(parameters.getString("source_id")); return new JSONObject(); }
        if (operation.equals("release_surface_input") || operation.equals("begin_surface_control")
                || operation.equals("end_surface_control")) { releaseInput(); return new JSONObject(); }
        if (operation.equals("list_displays")) return listDisplays();
        if (operation.equals("interact_surface")) {
            JSONArray events = parameters.getJSONArray("inputs");
            // A release-only preflight must not create a semantic connection.
            Target target = null;
            try { for (int i = 0; i < events.length(); i++) {
                JSONObject event = events.getJSONObject(i);
                String type = event.getString("type");
                if (type.equals("release")) { releaseInput(); continue; }
                if (target == null) target = target(parameters);
                switch (type) {
                    case "pointer": pointer(target, event); break;
                    case "scroll": scroll(target, event); break;
                    case "key": key(target.display, usbKey(event.getInt("usage")), event.getBoolean("down")); break;
                    case "text": insertText(target, event.getString("text")); break;
                    case "action": {
                        JSONObject action = event.getJSONObject("action");
                        JSONObject args = new JSONObject(action.getJSONObject("parameters").toString());
                        if (parameters.has("window_id")) args.put("window_id", parameters.get("window_id"));
                        if (parameters.has("display_id")) args.put("display_id", parameters.get("display_id"));
                        execute(new JSONObject().put("operation", action.getString("operation")).put("parameters", args));
                        break;
                    }
                    default: throw new IllegalArgumentException("Unknown device surface input: " + type);
                }
            } } catch (Exception error) {
                try { releaseInput(); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
                throw error;
            }
            return new JSONObject();
        }
        if (operation.equals("list_windows")) {
            JSONArray result = new JSONArray();
            List<AccessibilityWindowInfo> windows = windows();
            try { for (AccessibilityWindowInfo window : windows) result.put(describe(window)); }
            finally { for (AccessibilityWindowInfo window : windows) window.recycle(); }
            return new JSONObject().put("windows", result);
        }
        Target target = target(parameters);
        switch (operation) {
            case "prepare_surface_video": return prepareVideo(target);
            case "get_window_frame": return new JSONObject().put("left", target.bounds.left).put("top", target.bounds.top)
                    .put("width", target.bounds.width()).put("height", target.bounds.height());
            // target() already verified the window. Selection must not move the text caret.
            case "focus_window": break;
            case "tap": case "long_press": case "swipe": gesture(target, operation, parameters); break;
            case "set_input_text": replaceText(target, parameters); break;
            case "press_key": {
                String name = parameters.getString("key_code").toUpperCase(java.util.Locale.ROOT);
                if (name.equals("RECENTS")) name = "APP_SWITCH";
                if (name.equals("BACKSPACE")) name = "DEL";
                else if (name.equals("DELETE")) name = "FORWARD_DEL";
                else if (name.equals("LEFT") || name.equals("RIGHT") || name.equals("UP") || name.equals("DOWN")) name = "DPAD_" + name;
                if (name.equals("NOTIFICATIONS") || name.equals("QUICK_SETTINGS")) {
                    if (target.display != Display.DEFAULT_DISPLAY) throw new IllegalArgumentException("UI_UNSUPPORTED_KEY: System panels require the primary display");
                    Object status = Class.forName("android.os.ServiceManager").getMethod("getService", String.class).invoke(null, "statusbar");
                    Object service = Class.forName("com.android.internal.statusbar.IStatusBarService$Stub")
                            .getMethod("asInterface", android.os.IBinder.class).invoke(null, status);
                    if (name.equals("NOTIFICATIONS")) service.getClass().getMethod("expandNotificationsPanel").invoke(service);
                    else service.getClass().getMethod("expandSettingsPanel", String.class).invoke(service, (Object) null);
                } else {
                    int code = KeyEvent.keyCodeFromString(name.startsWith("KEYCODE_") ? name : "KEYCODE_" + name);
                    if (code == KeyEvent.KEYCODE_UNKNOWN) throw new IllegalArgumentException("UI_UNSUPPORTED_KEY: Unknown Android key: " + name);
                    // KeyEvent is delivered by display, never by accessibility window ID.
                    if (target.id != null && !target.focused)
                        throw new IllegalStateException("UI_FOCUS_REQUIRED: The selected Android window does not have keyboard focus");
                    input.key(target.display, code);
                }
                break;
            }
            default: throw new IllegalArgumentException("Unknown UI operation: " + operation);
        }
        return new JSONObject();
    }

    /** Enumerates attached source displays while excluding this session's output-only mirror. */
    private synchronized JSONObject listDisplays() throws Exception {
        JSONArray result = new JSONArray();
        for (Display display : context.getSystemService(DisplayManager.class).getDisplays()) {
            boolean mirror = false;
            for (VideoSource source : videoSources.values()) {
                if (source.mirror != null && source.mirror.outputDisplayId() == display.getDisplayId()) { mirror = true; break; }
            }
            if (mirror) continue;
            DisplayMetrics metrics = new DisplayMetrics(); display.getRealMetrics(metrics);
            result.put(new JSONObject().put("displayId", Integer.toString(display.getDisplayId())).put("title", display.getName())
                .put("width", metrics.widthPixels).put("height", metrics.heightPixels)
                .put("isPrimary", display.getDisplayId() == Display.DEFAULT_DISPLAY));
        }
        return new JSONObject().put("displays", result);
    }

    /** Retains the exact display geometry separately from the GPU mirror lifecycle. */
    private static final class VideoSource {
        final Target target;
        final int width, height;
        ShellDisplayMirror mirror;
        /** Pins source dimensions for the lifetime of one hardware encoder. */
        VideoSource(Target target, int width, int height) { this.target = target; this.width = width; this.height = height; }
    }

    /** Resolves a video target once without requesting projection or creating a pixel readback loop. */
    private synchronized JSONObject prepareVideo(Target target) throws Exception {
        if (stopping) throw new IllegalStateException("Android UI server is stopping");
        if (!videoSources.isEmpty()) throw new IllegalStateException("Another shell display video is active");
        Display screen = context.getSystemService(DisplayManager.class).getDisplay(target.display);
        if (screen == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The captured Android display has closed");
        DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
        Rect bounds = target.bounds;
        if (bounds.isEmpty() || !new Rect(0, 0, metrics.widthPixels, metrics.heightPixels).contains(bounds))
            throw new IllegalStateException("The captured window is outside the selected display");
        String id = java.util.UUID.randomUUID().toString();
        JSONObject result = new JSONObject().put("windowId", id).put("shellVideo", true).put("displayId", target.display)
                .put("sourceWidth", metrics.widthPixels).put("sourceHeight", metrics.heightPixels)
                .put("left", bounds.left).put("top", bounds.top).put("width", bounds.width()).put("height", bounds.height());
        videoSources.put(id, new VideoSource(target, metrics.widthPixels, metrics.heightPixels));
        return result;
    }

    /** Attaches one transferred GPU Surface to a previously resolved shell capture target. */
    synchronized void attachVideoSurface(String id, android.view.Surface output) throws Exception {
        VideoSource source = videoSources.get(id);
        if (source == null) throw new IllegalStateException("The shell capture target has ended");
        if (stopping || source.mirror != null) throw new IllegalStateException("The shell video source is unavailable");
        source.mirror = new ShellDisplayMirror(context, source.target.display, source.width, source.height, output);
    }

    /** Releases only the named mirror, including targets whose encoder failed during initialization. */
    synchronized void detachVideoSurface(String id) throws Exception {
        VideoSource source = videoSources.remove(id);
        if (source != null && source.mirror != null) source.mirror.close();
    }

    /** Validates pinned source geometry before returning more encoded frames. */
    synchronized void checkVideoSurface(String id) throws Exception {
        VideoSource source = videoSources.get(id);
        if (source == null || source.mirror == null) throw new IllegalStateException("The shell video source has ended");
        Display screen = context.getSystemService(DisplayManager.class).getDisplay(source.target.display);
        if (screen == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The captured Android display has closed");
        DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
        if (metrics.widthPixels != source.width || metrics.heightPixels != source.height)
            throw new IllegalStateException("The captured display changed size; reopen device video");
        if (source.target.id != null) {
            Target current = semanticTarget(source.target.id, source.target.display);
            if (current.display != source.target.display || !current.bounds.equals(source.target.bounds))
                throw new IllegalStateException("The captured window changed geometry; reopen device video");
        }
    }

    /** Releases all remaining GPU mirrors when the owner dies, even if semantic cleanup stalls. */
    synchronized void closeVideoSurfaces() throws Exception {
        Exception failure = null;
        for (String id : new ArrayList<>(videoSources.keySet())) {
            try { detachVideoSurface(id); }
            catch (Exception error) { if (failure == null) failure = error; else failure.addSuppressed(error); }
        }
        if (failure != null) throw failure;
    }

    /** Retains only immutable geometry after recycling Android's window descriptors. */
    private static final class Target {
        final String id, title;
        final int display;
        final Rect bounds, origin;
        final boolean focused;
        final android.graphics.Region visible;
        /** Retains the selected semantic window and its local coordinate origin. */
        Target(AccessibilityWindowInfo window, boolean selected) {
            id = Integer.toString(window.getId()); title = text(window.getTitle()); display = window.getDisplayId();
            bounds = new Rect(); window.getBoundsInScreen(bounds); origin = selected ? new Rect(bounds) : new Rect();
            focused = window.isFocused();
            visible = new android.graphics.Region();
            window.getRegionInScreen(visible);
        }
        /** Addresses display-wide native input and capture without opening UI semantics. */
        Target(int display, Rect bounds) {
            this.id = null; this.title = ""; this.display = display;
            focused = false; visible = null;
            this.bounds = bounds; this.origin = new Rect();
        }
    }

    /** Queries every display through one shell-owned system automation connection. */
    private List<AccessibilityWindowInfo> windows() throws Exception {
        SparseArray<List<AccessibilityWindowInfo>> displays = semantic().getWindowsOnAllDisplays();
        List<AccessibilityWindowInfo> result = new ArrayList<>();
        for (int i = 0; i < displays.size(); i++) result.addAll(displays.valueAt(i));
        return result;
    }

    /** Selects an exact window or the top application of the declared display without raising previews. */
    private Target target(JSONObject parameters) throws Exception {
        String id = parameters.has("window_id") ? parameters.getString("window_id") : null;
        int display = parameters.optInt("display_id", Display.DEFAULT_DISPLAY);
        if (id == null) {
            Display screen = context.getSystemService(DisplayManager.class).getDisplay(display);
            if (screen == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android display has closed");
            DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
            return new Target(display, new Rect(0, 0, metrics.widthPixels, metrics.heightPixels));
        }
        return semanticTarget(id, display);
    }

    /** Resolves semantic windows only for operations that need exposed UI nodes. */
    private Target semanticTarget(String id, int display) throws Exception {
        List<AccessibilityWindowInfo> windows = windows();
        try {
            AccessibilityWindowInfo selected = selectWindow(windows, id, display);
            if (selected == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android window is unavailable; refresh list_windows");
            return new Target(selected, id != null);
        } finally { for (AccessibilityWindowInfo window : windows) window.recycle(); }
    }

    /** Selects the upper application on exactly the requested display, or an explicit window. */
    private static AccessibilityWindowInfo selectWindow(List<AccessibilityWindowInfo> windows, String id, int display) {
        AccessibilityWindowInfo selected = null;
        for (AccessibilityWindowInfo candidate : windows) {
            boolean matches = id != null ? Integer.toString(candidate.getId()).equals(id)
                    : candidate.getDisplayId() == display && (display == Display.DEFAULT_DISPLAY ? candidate.isActive()
                    : candidate.getType() == AccessibilityWindowInfo.TYPE_APPLICATION);
            if (matches && (selected == null || candidate.getLayer() > selected.getLayer())) selected = candidate;
        }
        return selected;
    }

    /** Reads identity and root together. Only a live virtual display may be between activities. */
    JSONObject pageSnapshot(JSONObject parameters, boolean timedOut) throws Exception {
        if (stopping) throw new IllegalStateException("Android UI server is stopping");
        String id = parameters.has("window_id") ? parameters.getString("window_id") : null;
        int display = parameters.optInt("display_id", Display.DEFAULT_DISPLAY);
        boolean hosted = id == null && display != Display.DEFAULT_DISPLAY;
        Display screen = hosted ? context.getSystemService(DisplayManager.class).getDisplay(display) : null;
        if (hosted && screen == null)
            throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android display has closed");
        List<AccessibilityWindowInfo> windows = windows();
        try {
            AccessibilityWindowInfo window = selectWindow(windows, id, display);
            if (window == null) {
                if (hosted && !timedOut) return null;
                if (hosted) throw new IllegalStateException("UI_NOT_READY: The selected Android display has no accessible application window. Refresh list_windows");
                throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android window is unavailable; refresh list_windows");
            }
            AccessibilityNodeInfo root = window.getRoot();
            if (root == null) {
                if (hosted && !timedOut) return null;
                throw new IllegalStateException("UI_NOT_READY: The selected Android window has no UI tree");
            }
            try {
                // A window can already expose the next activity while all its nodes
                // still use the slide-in offset. Identical cached frames are not readiness.
                if (hosted) {
                    DisplayMetrics metrics = new DisplayMetrics();
                    screen.getRealMetrics(metrics);
                    Rect bounds = new Rect();
                    root.getBoundsInScreen(bounds);
                    Rect viewport = new Rect(0, 0, metrics.widthPixels, metrics.heightPixels);
                    // An oversized root can cover the entire display without being translated offscreen.
                    if (bounds.isEmpty() || (!viewport.contains(bounds) && !bounds.contains(viewport))) {
                        if (timedOut) throw new IllegalStateException("UI_NOT_READY: Android UI bounds " + bounds + " did not settle within " + viewport);
                        if (Build.VERSION.SDK_INT >= 34) semantic().clearCache();
                        else root.refresh();
                        return null;
                    }
                }
                Target target = new Target(window, id != null);
                return new JSONObject().put("windowId", target.id).put("displayId", target.display)
                        .put("packageName", text(root.getPackageName())).put("activityName", target.title)
                        .put("scope", id != null || parameters.has("display_id") ? "window" : "desktop")
                        .put("truncated", false).put("uiElements", node(root, target.origin));
            } finally { root.recycle(); }
        } finally { for (AccessibilityWindowInfo window : windows) window.recycle(); }
    }

    /** Obtains a live semantic root for the same immutable window identity. */
    private AccessibilityNodeInfo root(Target target) throws Exception {
        if (target.id == null) target = semanticTarget(null, target.display);
        List<AccessibilityWindowInfo> windows = windows();
        try {
            for (AccessibilityWindowInfo window : windows) if (Integer.toString(window.getId()).equals(target.id)) {
                AccessibilityNodeInfo root = window.getRoot();
                if (root == null) throw new IllegalStateException("UI_NOT_READY: The selected Android window has no UI tree");
                return root;
            }
            throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android window has closed");
        } finally { for (AccessibilityWindowInfo window : windows) window.recycle(); }
    }

    /** Exposes the same window schema as the ordinary Android provider. */
    private JSONObject describe(AccessibilityWindowInfo window) throws Exception {
        Rect bounds = new Rect(); window.getBoundsInScreen(bounds);
        AccessibilityNodeInfo root = window.getRoot();
        try {
            return new JSONObject().put("windowId", Integer.toString(window.getId())).put("displayId", window.getDisplayId())
                    .put("applicationLayer", window.getType() == AccessibilityWindowInfo.TYPE_APPLICATION ? window.getLayer() : null)
                    .put("title", text(window.getTitle())).put("packageName", root == null ? "" : text(root.getPackageName()))
                    .put("bounds", bounds(bounds)).put("isActive", window.isActive()).put("isFocused", window.isFocused()).put("isMinimized", false);
        } finally { if (root != null) root.recycle(); }
    }

    /** Serializes the complete exposed tree in the shared Host coordinate and property schema. */
    private JSONObject node(AccessibilityNodeInfo node, Rect origin) throws Exception {
        Rect bounds = new Rect(); node.getBoundsInScreen(bounds); bounds.offset(-origin.left, -origin.top);
        JSONArray children = new JSONArray(), actions = new JSONArray();
        for (AccessibilityNodeInfo.AccessibilityAction action : node.getActionList()) actions.put(action.getId());
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child != null) try { children.put(node(child, origin)); } finally { child.recycle(); }
        }
        return new JSONObject().put("className", nullable(node.getClassName())).put("resourceId", nullable(node.getViewIdResourceName()))
                .put("text", node.isPassword() ? JSONObject.NULL : nullable(node.getText()))
                .put("contentDesc", node.isPassword() ? JSONObject.NULL : nullable(node.getContentDescription()))
                .put("bounds", bounds(bounds)).put("isClickable", node.isClickable()).put("children", children)
                .put("properties", new JSONObject().put("isEnabled", node.isEnabled()).put("isFocused", node.isFocused())
                        .put("isFocusable", node.isFocusable()).put("isEditable", node.isEditable()).put("isVisible", node.isVisibleToUser())
                        .put("isScrollable", node.isScrollable()).put("isSelected", node.isSelected()).put("isCheckable", node.isCheckable())
                        .put("isChecked", node.isChecked()).put("isPassword", node.isPassword()).put("actions", actions));
    }

    /** Encodes bounds using the existing Host grammar. */
    private static String bounds(Rect rect) { return "[" + rect.left + "," + rect.top + "][" + rect.right + "," + rect.bottom + "]"; }

    /** Normalizes nullable Android text without changing resource identities. */
    private static String text(CharSequence value) { return value == null ? "" : value.toString(); }

    /** Preserves explicit null fields in the shared semantic schema. */
    private static Object nullable(CharSequence value) { return value == null ? JSONObject.NULL : value.toString(); }

    /** Rejects source-local points outside an explicitly locked window. */
    private float[] point(Target target, double x, double y) {
        if (!Double.isFinite(x) || !Double.isFinite(y) || x < 0 || y < 0
                || x >= target.bounds.width() || y >= target.bounds.height())
            throw new IllegalArgumentException("UI_INVALID_COORDINATES: Input coordinate is outside the selected window");
        Display screen = context.getSystemService(DisplayManager.class).getDisplay(target.display);
        if (screen == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The selected Android display has closed");
        DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
        if (x + target.origin.left < 0 || y + target.origin.top < 0
                || x + target.origin.left >= metrics.widthPixels || y + target.origin.top >= metrics.heightPixels)
            throw new IllegalArgumentException("UI_INVALID_COORDINATES: The selected window point is outside the visible display");
        return new float[]{(float) x + target.origin.left, (float) y + target.origin.top};
    }

    /** Injects mouse hover and button transitions directly while retaining one drag sequence. */
    private void pointer(Target target, JSONObject event) throws Exception {
        float[] point = point(target, event.getDouble("x"), event.getDouble("y"));
        String phase = event.getString("phase");
        int button = event.getInt("button");
        if (button < 0 || button > 2) throw new IllegalArgumentException("Invalid Android pointer button");
        int mask = new int[]{MotionEvent.BUTTON_PRIMARY, MotionEvent.BUTTON_SECONDARY, MotionEvent.BUTTON_TERTIARY}[button];
        if (pointerButtons != 0 && pointerDisplay != target.display) throw new IllegalStateException("Release input before changing displays");
        pointerDisplay = target.display; pointerX = point[0]; pointerY = point[1];
        if (phase.equals("down")) {
            if ((pointerButtons & mask) != 0) throw new IllegalStateException("Android pointer button is already held");
            boolean first = pointerButtons == 0;
            if (pointerButtons == 0) pointerDown = SystemClock.uptimeMillis();
            pointerButtons |= mask;
            if (first) mouse(pointerDisplay, MotionEvent.ACTION_DOWN, pointerButtons, pointerDown, pointerX, pointerY, 0, 0);
            mouseButton(MotionEvent.ACTION_BUTTON_PRESS, mask);
        } else if (phase.equals("up")) {
            if ((pointerButtons & mask) == 0) return;
            int held = pointerButtons;
            pointerButtons &= ~mask;
            try {
                mouseButton(MotionEvent.ACTION_BUTTON_RELEASE, mask);
                if (pointerButtons == 0) mouse(pointerDisplay, MotionEvent.ACTION_UP, 0, pointerDown, pointerX, pointerY, 0, 0);
            } catch (Exception error) { pointerButtons = held; throw error; }
        } else if (phase.equals("move")) {
            mouse(pointerDisplay, pointerButtons == 0 ? MotionEvent.ACTION_HOVER_MOVE : MotionEvent.ACTION_MOVE,
                    pointerButtons, pointerButtons == 0 ? 0 : pointerDown, pointerX, pointerY, 0, 0);
        } else throw new IllegalArgumentException("Invalid Android pointer phase");
    }

    /** Sends native button identity for secondary and middle mouse actions. */
    private void mouseButton(int action, int button) throws Exception {
        MotionEvent event = mouseEvent(action, pointerButtons, pointerDown, pointerX, pointerY, 0, 0);
        try {
            MotionEvent.class.getMethod("setActionButton", int.class).invoke(event, button);
            input.send(event, pointerDisplay);
        } finally { event.recycle(); }
    }

    /** Delivers wheel axes without converting each wheel update into an accessibility swipe. */
    private void scroll(Target target, JSONObject event) throws Exception {
        float[] point = point(target, event.getDouble("x"), event.getDouble("y"));
        if (pointerButtons != 0 && pointerDisplay != target.display) throw new IllegalStateException("Release input before changing displays");
        mouse(target.display, MotionEvent.ACTION_SCROLL, pointerButtons, pointerButtons == 0 ? 0 : pointerDown, point[0], point[1],
                (float) -event.getDouble("dx") / 48, (float) -event.getDouble("dy") / 48);
    }

    /** Constructs physical mouse events in display pixels. */
    private MotionEvent mouseEvent(int action, int buttons, long down, float x, float y, float horizontal, float vertical) {
        MotionEvent.PointerProperties properties = new MotionEvent.PointerProperties(); properties.id = 0; properties.toolType = MotionEvent.TOOL_TYPE_MOUSE;
        MotionEvent.PointerCoords coordinates = new MotionEvent.PointerCoords(); coordinates.x = x; coordinates.y = y; coordinates.pressure = buttons == 0 ? 0 : 1;
        coordinates.setAxisValue(MotionEvent.AXIS_HSCROLL, horizontal); coordinates.setAxisValue(MotionEvent.AXIS_VSCROLL, vertical);
        return MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, 1, new MotionEvent.PointerProperties[]{properties},
                new MotionEvent.PointerCoords[]{coordinates}, modifiers(), buttons, 1, 1, 0, 0, InputDevice.SOURCE_MOUSE, 0);
    }

    /** Recycles each native mouse event after the exact-display injector accepts it. */
    private void mouse(int display, int action, int buttons, long down, float x, float y, float horizontal, float vertical) throws Exception {
        MotionEvent event = mouseEvent(action, buttons, down, x, y, horizontal, vertical);
        try { input.send(event, display); } finally { event.recycle(); }
    }

    /** Injects continuous touchscreen strokes at display cadence and always returns the finger. */
    private void gesture(Target target, String operation, JSONObject parameters) throws Exception {
        boolean swipe = operation.equals("swipe");
        float[] start = point(target, parameters.getDouble(swipe ? "start_x" : "x"), parameters.getDouble(swipe ? "start_y" : "y"));
        float[] end = swipe ? point(target, parameters.getDouble("end_x"), parameters.getDouble("end_y")) : start;
        if (target.visible != null && !target.visible.contains((int) start[0], (int) start[1]))
            throw new IllegalStateException("UI_INPUT_REJECTED: The selected window is obscured at the gesture start");
        // A tap is a pair of ordered events. Only a swipe or long press needs a held interval.
        if (operation.equals("tap")) {
            long down = SystemClock.uptimeMillis();
            touch(target.display, MotionEvent.ACTION_DOWN, down, start[0], start[1]);
            touch(target.display, MotionEvent.ACTION_UP, down, start[0], start[1]);
            return;
        }
        long duration = swipe ? parameters.getLong("duration") : 600;
        if (duration < 1 || duration > 60000) throw new IllegalArgumentException("Gesture duration must be 1..60000 milliseconds");
        long down = SystemClock.uptimeMillis(); float x = start[0], y = start[1];
        touch(target.display, MotionEvent.ACTION_DOWN, down, x, y);
        boolean completed = false;
        try {
            while (true) {
                if (stopping) throw new InterruptedException("Android UI server is stopping");
                long elapsed = SystemClock.uptimeMillis() - down;
                if (elapsed >= duration) break;
                if (swipe) { float fraction = elapsed / (float) duration; x = start[0] + (end[0] - start[0]) * fraction; y = start[1] + (end[1] - start[1]) * fraction;
                    touch(target.display, MotionEvent.ACTION_MOVE, down, x, y); }
                Thread.sleep(Math.min(16, duration - elapsed));
            }
            x = end[0]; y = end[1]; completed = true;
        } finally { touch(target.display, completed ? MotionEvent.ACTION_UP : MotionEvent.ACTION_CANCEL, down, x, y); }
    }

    /** Uses genuine touchscreen events rather than AccessibilityService gesture dispatch. */
    private void touch(int display, int action, long down, float x, float y) throws Exception {
        MotionEvent event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0);
        event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
        try { input.send(event, display); } finally { event.recycle(); }
    }

    /** Preserves modifier state across physical key transitions on the controlled display. */
    private void key(int display, int code, boolean down) throws Exception {
        if (!down && !heldKeys.containsKey(code)) return;
        if (!heldKeys.isEmpty() && keyboardDisplay != display) throw new IllegalStateException("Release keys before changing displays");
        keyboardDisplay = display;
        long timestamp = SystemClock.uptimeMillis();
        long started = heldKeys.containsKey(code) ? heldKeys.get(code) : timestamp;
        int repeat = down && heldKeys.containsKey(code) ? 1 : 0;
        if (down) heldKeys.put(code, started); else heldKeys.remove(code);
        KeyEvent event = new KeyEvent(started, timestamp, down ? KeyEvent.ACTION_DOWN : KeyEvent.ACTION_UP, code, repeat,
                modifiers(), KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD);
        try { input.send(event, display); }
        catch (Exception error) { heldKeys.put(code, started); throw error; }
    }

    /** Computes Android's normalized left/right modifier masks from keys held by this owner. */
    private int modifiers() {
        int meta = 0;
        int[] codes = {KeyEvent.KEYCODE_CTRL_LEFT, KeyEvent.KEYCODE_CTRL_RIGHT, KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_SHIFT_RIGHT,
                KeyEvent.KEYCODE_ALT_LEFT, KeyEvent.KEYCODE_ALT_RIGHT, KeyEvent.KEYCODE_META_LEFT, KeyEvent.KEYCODE_META_RIGHT};
        int[] flags = {KeyEvent.META_CTRL_LEFT_ON, KeyEvent.META_CTRL_RIGHT_ON, KeyEvent.META_SHIFT_LEFT_ON, KeyEvent.META_SHIFT_RIGHT_ON,
                KeyEvent.META_ALT_LEFT_ON, KeyEvent.META_ALT_RIGHT_ON, KeyEvent.META_META_LEFT_ON, KeyEvent.META_META_RIGHT_ON};
        for (int i = 0; i < codes.length; i++) if (heldKeys.containsKey(codes[i])) meta |= flags[i];
        return KeyEvent.normalizeMetaState(meta);
    }

    /** Maps the shared USB keyboard usage contract onto Android's physical key codes. */
    private int usbKey(int usage) {
        if (usage >= 4 && usage <= 29) return KeyEvent.KEYCODE_A + usage - 4;
        if (usage >= 30 && usage <= 38) return KeyEvent.KEYCODE_1 + usage - 30;
        if (usage >= 58 && usage <= 69) return KeyEvent.KEYCODE_F1 + usage - 58;
        if (usage >= 224 && usage <= 231) return new int[]{113, 59, 57, 117, 114, 60, 58, 118}[usage - 224];
        switch (usage) {
            case 39: return KeyEvent.KEYCODE_0; case 40: return KeyEvent.KEYCODE_ENTER; case 41: return KeyEvent.KEYCODE_ESCAPE;
            case 42: return KeyEvent.KEYCODE_DEL; case 43: return KeyEvent.KEYCODE_TAB; case 44: return KeyEvent.KEYCODE_SPACE;
            case 45: return KeyEvent.KEYCODE_MINUS; case 46: return KeyEvent.KEYCODE_EQUALS; case 47: return KeyEvent.KEYCODE_LEFT_BRACKET;
            case 48: return KeyEvent.KEYCODE_RIGHT_BRACKET; case 49: return KeyEvent.KEYCODE_BACKSLASH; case 51: return KeyEvent.KEYCODE_SEMICOLON;
            case 52: return KeyEvent.KEYCODE_APOSTROPHE; case 53: return KeyEvent.KEYCODE_GRAVE; case 54: return KeyEvent.KEYCODE_COMMA;
            case 55: return KeyEvent.KEYCODE_PERIOD; case 56: return KeyEvent.KEYCODE_SLASH; case 57: return KeyEvent.KEYCODE_CAPS_LOCK;
            case 73: return KeyEvent.KEYCODE_INSERT; case 74: return KeyEvent.KEYCODE_MOVE_HOME; case 75: return KeyEvent.KEYCODE_PAGE_UP;
            case 76: return KeyEvent.KEYCODE_FORWARD_DEL; case 77: return KeyEvent.KEYCODE_MOVE_END; case 78: return KeyEvent.KEYCODE_PAGE_DOWN;
            case 79: return KeyEvent.KEYCODE_DPAD_RIGHT; case 80: return KeyEvent.KEYCODE_DPAD_LEFT; case 81: return KeyEvent.KEYCODE_DPAD_DOWN;
            case 82: return KeyEvent.KEYCODE_DPAD_UP;
            case 70: return KeyEvent.KEYCODE_SYSRQ; case 71: return KeyEvent.KEYCODE_SCROLL_LOCK; case 72: return KeyEvent.KEYCODE_BREAK;
            case 83: return KeyEvent.KEYCODE_NUM_LOCK; case 84: return KeyEvent.KEYCODE_NUMPAD_DIVIDE;
            case 85: return KeyEvent.KEYCODE_NUMPAD_MULTIPLY; case 86: return KeyEvent.KEYCODE_NUMPAD_SUBTRACT;
            case 87: return KeyEvent.KEYCODE_NUMPAD_ADD; case 88: return KeyEvent.KEYCODE_NUMPAD_ENTER;
            case 89: case 90: case 91: case 92: case 93: case 94: case 95: case 96: case 97: return KeyEvent.KEYCODE_NUMPAD_1 + usage - 89;
            case 98: return KeyEvent.KEYCODE_NUMPAD_0; case 99: return KeyEvent.KEYCODE_NUMPAD_DOT;
            case 100: return KeyEvent.KEYCODE_BACKSLASH; case 101: return KeyEvent.KEYCODE_MENU; case 103: return KeyEvent.KEYCODE_NUMPAD_EQUALS;
            default: throw new IllegalArgumentException("UI_UNSUPPORTED_KEY: Unsupported USB keyboard usage: " + usage);
        }
    }

    /** Locates one exact editable field for the existing set-input-text operation. */
    private void replaceText(Target target, JSONObject parameters) throws Exception {
        AccessibilityNodeInfo root = root(target);
        List<AccessibilityNodeInfo> matches = new ArrayList<>();
        try {
            findInputs(root, parameters.optString("resource_id", null), matches);
            if (matches.size() != 1) throw new IllegalStateException("UI_INPUT_TARGET: Select one unique editable input by resource_id or input focus");
            setText(matches.get(0), parameters.getString("text"));
        } finally { for (AccessibilityNodeInfo match : matches) match.recycle(); root.recycle(); }
    }

    /** Retains matching editable nodes while recycling each traversal reference. */
    private void findInputs(AccessibilityNodeInfo node, String resource, List<AccessibilityNodeInfo> matches) {
        if (node.isEditable() && (resource == null ? node.isFocused() : resource.equals(node.getViewIdResourceName())))
            matches.add(AccessibilityNodeInfo.obtain(node));
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            if (child != null) try { findInputs(child, resource, matches); } finally { child.recycle(); }
        }
    }

    /** Inserts arbitrary Unicode at the focused selection without shell escaping or clipboard changes. */
    private void insertText(Target target, String value) throws Exception {
        AccessibilityNodeInfo root = root(target);
        try {
            AccessibilityNodeInfo node = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
            if (node == null) throw new IllegalStateException("UI_INPUT_TARGET: Select an editable field on the controlled device");
            try {
                if (!node.isEditable() || node.isPassword()) throw new IllegalStateException("UI_INPUT_TARGET: The focused field does not expose an editable text selection");
                String current = node.isShowingHintText() ? "" : text(node.getText());
                // Empty editors expose no caret on some Android implementations; their insertion point is unambiguous.
                int start = current.isEmpty() ? 0 : Math.min(node.getTextSelectionStart(), node.getTextSelectionEnd());
                int end = current.isEmpty() ? 0 : Math.max(node.getTextSelectionStart(), node.getTextSelectionEnd());
                if (start < 0 || end > current.length()) throw new IllegalStateException("Android did not expose the focused text selection");
                setText(node, current.substring(0, start) + value + current.substring(end));
                if (!node.refresh()) throw new IllegalStateException("The edited Android field is no longer available");
                int caret = start + value.length();
                if (node.getTextSelectionStart() != caret || node.getTextSelectionEnd() != caret) {
                    Bundle selection = new Bundle(); selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret);
                    selection.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret);
                    if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection))
                        throw new IllegalStateException("Android rejected the updated text selection");
                }
            } finally { node.recycle(); }
        } finally { root.recycle(); }
    }

    /** Applies an explicit text replacement through the system automation connection. */
    private void setText(AccessibilityNodeInfo node, String text) {
        Bundle arguments = new Bundle(); arguments.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text);
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)) throw new IllegalStateException("UI_INPUT_REJECTED: Android rejected text input");
    }

    /** Delivers a still frame on the capture worker without waiting for callbacks. */
    void capture(JSONObject request, Executor worker, DisplayWindow.Preview preview,
            BiConsumer<JSONObject, Exception> complete) {
        try {
            if (stopping) throw new IllegalStateException("Android UI server is stopping");
            JSONObject parameters = request.getJSONObject("parameters");
            Target target = target(parameters);
            boolean jpeg = request.getString("operation").equals("capture_surface");
            if (preview != null) {
                if (target.id != null || target.display <= Display.DEFAULT_DISPLAY || target.display != preview.displayId)
                    throw new IllegalStateException("Hosted preview does not match the requested display");
                previewTail = previewTail.thenComposeAsync(ignored ->
                        capturePreview(preview, target, parameters, jpeg, worker, (frame, failure) -> {
                            // A Surface recreation can race PixelCopy. Retry only the same display,
                            // using its independent capture path without the stale preview.
                            if (failure != null && !stopping) capture(request, worker, null, complete);
                            else complete.accept(frame, failure);
                        }), worker);
                return;
            }
            if (Build.VERSION.SDK_INT >= 34) {
                complete.accept(encodeScreenshot(captureDisplay(target), target, parameters, jpeg), null);
                return;
            }
            Display screen = context.getSystemService(DisplayManager.class).getDisplay(target.display);
            if (screen == null) throw new IllegalStateException("UI_WINDOW_UNAVAILABLE: The captured Android display has closed");
            DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
            Rect bounds = new Rect(0, 0, metrics.widthPixels, metrics.heightPixels);
            // Android 11/12 reject captureLayers on a detached mirror. Render the selected stack
            // in its current logical orientation, including when the hosted preview is minimized.
            Handler main = new Handler(Looper.getMainLooper());
            CompletableFuture<Boolean> ready = new CompletableFuture<>();
            Runnable timeout = () -> ready.complete(false);
            ImageReader reader = ImageReader.newInstance(bounds.width(), bounds.height(), PixelFormat.RGBA_8888,
                    2, HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE);
            AutoCloseable projection;
            try {
                reader.setOnImageAvailableListener(source -> ready.complete(true), main);
                projection = ShellDisplayMirror.projectLayerStack(screen, reader.getSurface(), Surface.ROTATION_0, bounds, bounds);
            } catch (Exception error) {
                reader.close();
                throw error;
            }
            main.postDelayed(timeout, 2000);
            ready.thenAcceptAsync(received -> {
                main.removeCallbacks(timeout);
                try {
                    Bitmap image;
                    try (reader; projection) {
                        if (!received) throw new IllegalStateException("UI_TIMEOUT: Timed out capturing Android display " + target.display);
                        image = readFrame(reader);
                    }
                    complete.accept(encodeScreenshot(image, target, parameters, jpeg), null);
                } catch (Exception error) { complete.accept(null, error); }
            }, worker);
        } catch (Exception error) { complete.accept(null, error); }
    }

    /** Serializes preview buffers while leaving the worker free for other display requests. */
    private CompletableFuture<Void> capturePreview(DisplayWindow.Preview preview, Target target,
            JSONObject parameters, boolean jpeg, Executor worker, BiConsumer<JSONObject, Exception> complete) {
        Handler main = new Handler(Looper.getMainLooper());
        CompletableFuture<Bitmap> copied = new CompletableFuture<>();
        Runnable timeout = () -> copied.completeExceptionally(new IllegalStateException("Hosted preview copy timed out"));
        main.postDelayed(timeout, 2000);
        try {
            Bitmap image = Bitmap.createBitmap(target.bounds.width(), target.bounds.height(), Bitmap.Config.ARGB_8888);
            requestPreview(preview, image, main, worker, copied);
        } catch (RuntimeException error) { copied.completeExceptionally(error); }
        return copied.handleAsync((image, failure) -> {
            main.removeCallbacks(timeout);
            if (failure != null) {
                complete.accept(null, new IllegalStateException(failure.getMessage(), failure));
                return null;
            }
            try {
                if (stopping || !preview.valid()) {
                    image.recycle();
                    throw new IllegalStateException("Hosted preview changed before encoding");
                }
                JSONObject frame = encodeScreenshot(image, target, parameters, jpeg);
                if (stopping || !preview.valid()) throw new IllegalStateException("Hosted preview closed during capture");
                complete.accept(frame, null);
            } catch (Exception error) { complete.accept(null, error); }
            return null;
        }, worker);
    }

    /** Waits for the first queued buffer on this exact Surface within the original deadline. */
    private void requestPreview(DisplayWindow.Preview preview, Bitmap image, Handler main, Executor worker,
            CompletableFuture<Bitmap> copied) {
        try {
            if (copied.isDone() || stopping || !preview.valid())
                throw new IllegalStateException("Hosted preview changed before capture");
            PixelCopy.request(preview.surface, image, status -> {
                if (status == PixelCopy.ERROR_SOURCE_NO_DATA && !copied.isDone() && !stopping && preview.valid()) {
                    main.postDelayed(() -> {
                        if (stopping || copied.isDone()) image.recycle();
                        else worker.execute(() -> requestPreview(preview, image, main, worker, copied));
                    }, 16);
                    return;
                }
                if (status == PixelCopy.SUCCESS && copied.complete(image)) return;
                // A timeout cannot release the destination until PixelCopy has finished writing it.
                image.recycle();
                copied.completeExceptionally(new IllegalStateException("Hosted preview copy failed: " + status));
            }, main);
        } catch (RuntimeException error) {
            image.recycle();
            copied.completeExceptionally(error);
        }
    }

    /** Copies the queued frame before returning its hardware buffer to the compositor. */
    private static Bitmap readFrame(ImageReader reader) {
        try (Image frame = reader.acquireLatestImage()) {
            if (frame == null) throw new IllegalStateException("UI_NOT_READY: Android returned no display frame");
            try (HardwareBuffer buffer = frame.getHardwareBuffer()) {
                if (buffer == null) throw new IllegalStateException("Android returned no display buffer");
                Bitmap wrapped = Bitmap.wrapHardwareBuffer(buffer, null);
                if (wrapped == null) throw new IllegalStateException("Android returned an invalid display buffer");
                try { return wrapped.copy(Bitmap.Config.ARGB_8888, false); } finally { wrapped.recycle(); }
            }
        }
    }

    /** Captures a logical display through WindowManager on Android 14 and newer. */
    private static Bitmap captureDisplay(Target target) throws Exception {
        Method captureDisplay = displayCaptureMethod();
        Class<?>[] parameterTypes = captureDisplay.getParameterTypes();
        Class<?> capture = parameterTypes[1].getDeclaringClass();
        if (capture == null || capture != parameterTypes[2].getDeclaringClass())
            throw new IllegalStateException("Android display capture types have different owners: " + captureDisplay);
        Object listener = capture.getMethod("createSyncCaptureListener").invoke(null);
        if (!parameterTypes[2].isInstance(listener))
            throw new IllegalStateException("Android display capture returned an incompatible listener");
        Object manager = Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowManagerService").invoke(null);
        captureDisplay.invoke(manager, target.display, null, listener);
        Object buffer = listener.getClass().getMethod("getBuffer").invoke(listener);
        if (buffer == null) throw new IllegalStateException("Android compositor returned no display screenshot");
        HardwareBuffer hardware = (HardwareBuffer) buffer.getClass().getMethod("getHardwareBuffer").invoke(buffer);
        try {
            Bitmap wrapped = (Bitmap) buffer.getClass().getMethod("asBitmap").invoke(buffer);
            if (wrapped == null) throw new IllegalStateException("Android compositor returned an invalid display screenshot");
            try { return wrapped.copy(Bitmap.Config.ARGB_8888, false); } finally { wrapped.recycle(); }
        } finally { if (hardware != null) hardware.close(); }
    }

    /** Crops the selected window before encoding either a PNG or a scaled JPEG snapshot. */
    private static JSONObject encodeScreenshot(Bitmap image, Target target, JSONObject parameters, boolean jpeg) throws Exception {
        if (image == null) throw new IllegalStateException("Android rejected the display screenshot");
        try {
            if (!target.origin.isEmpty() && (target.bounds.left < 0 || target.bounds.top < 0
                    || target.bounds.right > image.getWidth() || target.bounds.bottom > image.getHeight()))
                throw new IllegalStateException("The selected window extends beyond the captured display");
            if (jpeg && (parameters.getInt("max_width") <= 0 || parameters.getInt("quality") < 1 || parameters.getInt("quality") > 100))
                throw new IllegalArgumentException("Invalid Android snapshot size or JPEG quality");
            Bitmap frame = target.origin.isEmpty() ? image : Bitmap.createBitmap(image, target.bounds.left, target.bounds.top, target.bounds.width(), target.bounds.height());
            try {
                int width = jpeg ? Math.min(frame.getWidth(), parameters.getInt("max_width")) : frame.getWidth();
                int height = Math.max(1, frame.getHeight() * width / frame.getWidth());
                Bitmap scaled = jpeg ? Bitmap.createScaledBitmap(frame, width, height, true) : frame;
                try {
                    ByteArrayOutputStream output = new ByteArrayOutputStream();
                    if (!scaled.compress(jpeg ? Bitmap.CompressFormat.JPEG : Bitmap.CompressFormat.PNG, jpeg ? parameters.getInt("quality") : 100, output))
                        throw new IllegalStateException("Android could not encode the display screenshot");
                    String encoded = Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP);
                    return jpeg ? new JSONObject().put("jpegBase64", encoded).put("width", width).put("height", height)
                            .put("sourceWidth", frame.getWidth()).put("sourceHeight", frame.getHeight()) : new JSONObject().put("pngBase64", encoded);
                } finally { if (scaled != frame) scaled.recycle(); }
            } finally { if (frame != image) frame.recycle(); }
        } finally { image.recycle(); }
    }

    /** Resolves the capture contract from WindowManager so framework class moves preserve its exact types. */
    private static Method displayCaptureMethod() throws Exception {
        Method selected = null;
        for (Method method : Class.forName("android.view.IWindowManager").getMethods()) {
            if (!method.getName().equals("captureDisplay")) continue;
            Class<?>[] types = method.getParameterTypes();
            if (types.length != 3 || types[0] != int.class || method.getReturnType() != void.class) continue;
            if (selected != null) throw new IllegalStateException("Android exposes multiple display capture contracts");
            selected = method;
        }
        if (selected == null) throw new NoSuchMethodException("Android WindowManager has no display capture contract");
        return selected;
    }

    /** Returns only mouse buttons and physical keys injected by this UI-server owner. */
    private void releaseInput() throws Exception {
        Exception failure = null;
        if (pointerButtons != 0) {
            try {
                mouse(pointerDisplay, MotionEvent.ACTION_CANCEL, 0, pointerDown, pointerX, pointerY, 0, 0);
                pointerButtons = 0;
            } catch (Exception error) { failure = error; }
        }
        for (int code : new ArrayList<>(heldKeys.keySet())) {
            try { key(keyboardDisplay, code, false); }
            catch (Exception error) { if (failure == null) failure = error; else failure.addSuppressed(error); }
        }
        if (failure != null) throw failure;
    }

    /** Interrupts long gestures before owner-death cleanup is queued. */
    void requestStop() { stopping = true; }

    /** Releases injected state and the system semantic connection on the owning worker. */
    @Override public void close() throws Exception {
        stopping = true;
        try { releaseInput(); }
        finally { try { if (automation != null) destroy(automation); } finally { callbacks.quitSafely(); } }
    }

    /** Disconnects the hidden shell connection without depending on non-SDK compile stubs. */
    private static void destroy(UiAutomation value) throws Exception { UiAutomation.class.getMethod("destroy").invoke(value); }
}
