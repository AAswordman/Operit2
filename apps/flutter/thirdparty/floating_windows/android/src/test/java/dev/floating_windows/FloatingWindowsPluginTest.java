package dev.floating_windows;

import android.view.WindowManager;
import android.view.View;
import android.os.Looper;
import io.flutter.embedding.android.FlutterView;
import io.flutter.embedding.engine.FlutterEngine;
import io.flutter.embedding.engine.FlutterJNI;
import io.flutter.embedding.engine.dart.DartExecutor;
import io.flutter.embedding.engine.loader.FlutterLoader;
import io.flutter.embedding.engine.renderer.FlutterRenderer;
import io.flutter.embedding.engine.systemchannels.LifecycleChannel;
import io.flutter.embedding.engine.plugins.FlutterPlugin.FlutterPluginBinding;
import io.flutter.embedding.engine.plugins.PluginRegistry;
import io.flutter.plugin.common.BinaryMessenger;
import io.flutter.plugin.common.MethodCall;
import io.flutter.plugin.common.MethodChannel;
import io.flutter.plugin.common.StandardMethodCodec;
import io.flutter.plugin.platform.PlatformView;
import io.flutter.plugin.platform.PlatformViewFactory;
import io.flutter.plugin.platform.PlatformViewsController;
import io.flutter.plugin.platform.PlatformViewsController2;
import io.flutter.plugin.platform.PlatformViewsControllerDelegator;
import java.nio.ByteBuffer;
import java.util.HashMap;
import java.util.Map;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowSettings;
import org.robolectric.util.ReflectionHelpers;
import org.mockito.InOrder;
import org.mockito.ArgumentCaptor;

import static org.junit.Assert.*;
import static org.mockito.ArgumentMatchers.*;
import static org.mockito.Mockito.*;
import static org.robolectric.Shadows.shadowOf;

/** Exercises native surface ownership with distinct executor and messenger identities. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 28, manifest = Config.NONE)
public class FloatingWindowsPluginTest {
    private FloatingWindowsPlugin owner;
    private FloatingWindowsPlugin child;
    private FlutterEngine engine;
    private FlutterView view;
    private WindowManager manager;
    private LifecycleChannel lifecycle;
    private PlatformViewsController platformViews;
    private PlatformViewsController2 platformViews2;
    private Object surface;
    private Map<String, Object> surfaces;

    /** Registers a child engine whose plugin binding exposes its executor as the messenger. */
    @Before
    public void setUp() throws Exception {
        surfaces = ReflectionHelpers.getStaticField(FloatingWindowsPlugin.class, "surfaces");
        surfaces.clear();
        owner = attach(mock(BinaryMessenger.class));
        DartExecutor executor = mock(DartExecutor.class);
        BinaryMessenger delegate = mock(BinaryMessenger.class);
        when(executor.getBinaryMessenger()).thenReturn(delegate);
        assertNotSame(executor, delegate);
        child = attach(executor);
        engine = mock(FlutterEngine.class);
        view = mock(FlutterView.class);
        manager = mock(WindowManager.class);
        lifecycle = mock(LifecycleChannel.class);
        platformViews = mock(PlatformViewsController.class);
        platformViews2 = mock(PlatformViewsController2.class);
        when(engine.getPlatformViewsController()).thenReturn(platformViews);
        when(engine.getPlatformViewsController2()).thenReturn(platformViews2);
        when(engine.getLifecycleChannel()).thenReturn(lifecycle);
        PluginRegistry registry = mock(PluginRegistry.class);
        when(engine.getDartExecutor()).thenReturn(executor);
        when(engine.getPlugins()).thenReturn(registry);
        when(registry.get(FloatingWindowsPlugin.class)).thenReturn(child);
        Class<?> surfaceType = Class.forName("dev.floating_windows.FloatingWindowsPlugin$Surface");
        surface = ReflectionHelpers.callConstructor(surfaceType);
        ReflectionHelpers.setField(surface, "id", "pet");
        ReflectionHelpers.setField(surface, "engine", engine);
        ReflectionHelpers.setField(surface, "view", view);
        ReflectionHelpers.setField(surface, "manager", manager);
        ReflectionHelpers.setField(surface, "owner", ReflectionHelpers.getField(owner, "messenger"));
        ReflectionHelpers.setField(surface, "params", new WindowManager.LayoutParams(200, 280));
        surfaces.put("pet", surface);
    }

    /** Clears the process-level surface registry without constructing native Flutter engines. */
    @After
    public void tearDown() {
        surfaces.clear();
        FloatingWindowsPlugin.setEngineConfigurer(null);
    }

    /** Attaches the real plugin handler to an Android context and a supplied messenger. */
    private FloatingWindowsPlugin attach(BinaryMessenger messenger) {
        FloatingWindowsPlugin plugin = new FloatingWindowsPlugin();
        FlutterPluginBinding binding = mock(FlutterPluginBinding.class);
        when(binding.getApplicationContext()).thenReturn(RuntimeEnvironment.getApplication());
        when(binding.getBinaryMessenger()).thenReturn(messenger);
        plugin.onAttachedToEngine(binding);
        return plugin;
    }

    /** Creates native views through Flutter's real channel without an Activity, including while hidden. */
    @Test
    public void overlayInitializesPlatformViewChannelBeforeDartAndRetainsItAcrossHideShow() {
        platformViews = new PlatformViewsController();
        platformViews.setFlutterJNI(mock(FlutterJNI.class));
        platformViews2 = new PlatformViewsController2();
        when(engine.getPlatformViewsController()).thenReturn(platformViews);
        when(engine.getPlatformViewsController2()).thenReturn(platformViews2);
        when(engine.getPlatformViewsControllerDelegator()).thenReturn(
            new PlatformViewsControllerDelegator(platformViews, platformViews2));
        when(engine.getRenderer()).thenReturn(mock(FlutterRenderer.class));
        ReflectionHelpers.setField(surface, "windowContext", RuntimeEnvironment.getApplication());
        PlatformViewFactory factory = mock(PlatformViewFactory.class);
        when(factory.create(eq(RuntimeEnvironment.getApplication()), anyInt(), isNull())).thenAnswer(call -> {
            PlatformView platformView = mock(PlatformView.class);
            when(platformView.getView()).thenReturn(new View(RuntimeEnvironment.getApplication()));
            return platformView;
        });
        platformViews.getRegistry().registerViewFactory("test/native-view", factory);
        FloatingWindowsPlugin.setEngineConfigurer(configuredEngine ->
            assertNotNull(platformViews.getPlatformViewsChannel()));
        DartExecutor executor = engine.getDartExecutor();
        FlutterLoader loader = mock(FlutterLoader.class);
        when(loader.findAppBundlePath()).thenReturn("flutter_assets");

        ReflectionHelpers.callStaticMethod(FloatingWindowsPlugin.class, "start",
            ReflectionHelpers.ClassParameter.from((Class<Object>) surface.getClass(), surface),
            ReflectionHelpers.ClassParameter.from(FlutterLoader.class, loader),
            ReflectionHelpers.ClassParameter.from(String.class, "{}"));

        ArgumentCaptor<BinaryMessenger.BinaryMessageHandler> handler =
            ArgumentCaptor.forClass(BinaryMessenger.BinaryMessageHandler.class);
        InOrder order = inOrder(executor, manager, view);
        order.verify(executor).setMessageHandler(eq("flutter/platform_views"), handler.capture());
        order.verify(manager).addView(eq(view), any(WindowManager.LayoutParams.class));
        order.verify(view).attachToFlutterEngine(engine);
        order.verify(executor).executeDartEntrypoint(any(DartExecutor.DartEntrypoint.class), anyList());

        createPlatformView(handler.getValue(), 1);
        ReflectionHelpers.setField(surface, "configured", true);
        MethodChannel.Result hidden = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("hide", null), hidden);
        verify(hidden).success(null);
        createPlatformView(handler.getValue(), 2);
        ShadowSettings.setCanDrawOverlays(true);
        MethodChannel.Result shown = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("show", null), shown);
        verify(shown).success(null);
        createPlatformView(handler.getValue(), 3);
        verify(executor, times(1)).setMessageHandler(eq("flutter/platform_views"), any());
        assertNotNull(platformViews.getPlatformViewById(1));
        assertNotNull(platformViews.getPlatformViewById(2));
        assertNotNull(platformViews.getPlatformViewById(3));
        platformViews.onDetachedFromJNI();
        platformViews.detach();
        platformViews2.detach();
    }

    /** Sends the same hybrid platform-view creation message used by ExpensiveAndroidViewController. */
    private void createPlatformView(BinaryMessenger.BinaryMessageHandler handler, int id) {
        ByteBuffer message = StandardMethodCodec.INSTANCE.encodeMethodCall(new MethodCall("create", Map.of(
            "id", id, "viewType", "test/native-view", "direction", View.LAYOUT_DIRECTION_LTR, "hybrid", true)));
        message.flip();
        BinaryMessenger.BinaryReply reply = mock(BinaryMessenger.BinaryReply.class);
        handler.onMessage(message, reply);
        ArgumentCaptor<ByteBuffer> response = ArgumentCaptor.forClass(ByteBuffer.class);
        verify(reply).reply(response.capture());
        response.getValue().flip();
        assertNull(StandardMethodCodec.INSTANCE.decodeEnvelope(response.getValue()));
    }

    /** Configures and reads the child's own surface despite different messenger wrappers. */
    @Test
    public void childConfiguresAndReadsItsSurface() {
        Map<String, Object> options = new HashMap<>();
        options.put("role", "floating_windows.window");
        options.put("width", 160);
        options.put("height", 240);
        MethodChannel.Result configured = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", options), configured);
        verify(configured).success(null);
        verify(configured, never()).error(anyString(), any(), any());

        MethodChannel.Result bounds = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("getBounds", null), bounds);
        Map<String, Object> expected = new HashMap<>();
        expected.put("x", 0.0f);
        expected.put("y", 0.0f);
        expected.put("width", 160.0f);
        expected.put("height", 240.0f);
        verify(bounds).success(expected);
        verify(bounds, never()).error(anyString(), any(), any());
    }

    /** Keeps a translucent overlay's real window bounds and engine through a screenshot. */
    @Test
    @Config(sdk = 34)
    public void glassWindowResizesAndReattachesWithoutBlockingOutsideTouches() {
        var context = RuntimeEnvironment.getApplication();
        var dialog = new android.app.Dialog(context, android.R.style.Theme_Material_Dialog_NoActionBar);
        dialog.setContentView(new View(context));
        ShadowSettings.setCanDrawOverlays(true);
        ReflectionHelpers.setField(surface, "windowContext", context);
        ReflectionHelpers.setField(surface, "glass", dialog);
        WindowManager.LayoutParams initial = ReflectionHelpers.getField(surface, "params");
        initial.type = WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY;
        initial.flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE;
        MethodChannel.Result result = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", Map.of("role", "floating_windows.window", "fill", true)), result);
        child.onMethodCall(new MethodCall("show", null), result);
        assertTrue(dialog.isShowing());
        var bounds = dialog.getWindow().getAttributes();
        assertEquals(WindowManager.LayoutParams.MATCH_PARENT, bounds.height);
        assertEquals(1f, bounds.alpha, 0);
        child.onMethodCall(new MethodCall("update", Map.of("fill", false, "x", 0, "y", 400, "width", 360, "height", 400)), result);
        assertEquals(400, bounds.y);
        assertEquals(400, bounds.height);
        assertEquals(360, bounds.width);
        assertNotEquals(0, bounds.flags & WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL);
        assertEquals(0, bounds.flags & (WindowManager.LayoutParams.FLAG_DIM_BEHIND | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE));
        child.onMethodCall(new MethodCall("hide", null), result);
        assertFalse(dialog.isShowing());
        child.onMethodCall(new MethodCall("show", null), result);
        assertTrue(dialog.isShowing());
        assertEquals(400, dialog.getWindow().getAttributes().y);
        child.onMethodCall(new MethodCall("update", Map.of("fill", true)), result);
        assertEquals(0, bounds.y);
        assertEquals(WindowManager.LayoutParams.MATCH_PARENT, bounds.height);
        child.onMethodCall(new MethodCall("hide", null), result);
        verify(result, times(7)).success(null);
        verify(view, times(2)).attachToFlutterEngine(engine);
        verify(view, times(2)).detachFromFlutterEngine();
        verify(engine, never()).destroy();
    }

    /** Verifies blur requests independently of the emulator's compositor capabilities. */
    @Test
    @Config(sdk = 34)
    public void bubbleSuspendsBlurUntilExpanded() {
        var context = RuntimeEnvironment.getApplication();
        var dialog = mock(android.app.Dialog.class);
        var window = mock(android.view.Window.class);
        when(dialog.getWindow()).thenReturn(window);
        ShadowSettings.setCanDrawOverlays(true);
        ReflectionHelpers.setField(surface, "windowContext", context);
        ReflectionHelpers.setField(surface, "glass", dialog);
        MethodChannel.Result result = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", Map.of("role", "floating_windows.window", "fill", true)), result);
        child.onMethodCall(new MethodCall("show", null), result);
        child.onMethodCall(new MethodCall("update", Map.of("fill", false, "width", 60, "height", 60,
            "draggable", true, "backgroundBlur", false)), result);
        child.onMethodCall(new MethodCall("update", Map.of("fill", false, "width", 360, "height", 400,
            "draggable", false, "backgroundBlur", true)), result);
        verify(result, times(4)).success(null);
        int radius = Math.round(28 * context.getResources().getDisplayMetrics().density);
        InOrder order = inOrder(window);
        order.verify(window).setBackgroundBlurRadius(radius);
        order.verify(window).setBackgroundBlurRadius(0);
        order.verify(window).setBackgroundBlurRadius(radius);
        verify(view).attachToFlutterEngine(engine);
    }

    /** Fill geometry ignores bars and the controlled application's keyboard. */
    @Test
    public void fillExtendsBeyondInsetsWithoutFocusOrTouchInterception() {
        Map<String, Object> options = new HashMap<>();
        options.put("role", "floating_windows.window");
        options.put("fill", true);
        options.put("clickThrough", true);
        MethodChannel.Result result = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", options), result);
        verify(result).success(null);
        WindowManager.LayoutParams params = ReflectionHelpers.getField(surface, "params");
        assertEquals(WindowManager.LayoutParams.MATCH_PARENT, params.width);
        assertEquals(WindowManager.LayoutParams.MATCH_PARENT, params.height);
        assertEquals(0, params.x);
        assertEquals(0, params.y);
        assertEquals(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING, params.softInputMode);
        int flags = WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
            | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
            | WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
            | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE;
        assertEquals(flags, params.flags & flags);
        assertEquals(WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES, params.layoutInDisplayCutoutMode);
    }

    /** Modern overlays also opt out of WindowManager's inset fitting. */
    @Test
    @Config(sdk = 30)
    public void modernFillIncludesCutoutsAndAllSystemInsets() {
        MethodChannel.Result result = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", Map.of(
            "role", "floating_windows.window", "fill", true, "clickThrough", true)), result);
        verify(result).success(null);
        WindowManager.LayoutParams params = ReflectionHelpers.getField(surface, "params");
        assertEquals(0, params.getFitInsetsTypes());
        assertEquals(WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS, params.layoutInDisplayCutoutMode);
    }

    /** Accessibility bounds already use physical pixels and must not be scaled twice. */
    @Test
    public void nativeScreenBoundsPreservePhysicalWindowCoordinates() {
        MethodChannel.Result result = mock(MethodChannel.Result.class);
        child.onMethodCall(new MethodCall("configure", Map.of(
            "role", "floating_windows.window", "clickThrough", true,
            "screenBounds", Map.of("left", 80, "top", 120, "right", 1280, "bottom", 920))), result);
        verify(result).success(null);
        WindowManager.LayoutParams params = ReflectionHelpers.getField(surface, "params");
        assertEquals(80, params.x);
        assertEquals(120, params.y);
        assertEquals(1200, params.width);
        assertEquals(800, params.height);
        assertEquals(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING, params.softInputMode);
        child.onMethodCall(new MethodCall("update", Map.of(
            "screenBounds", Map.of("left", 0, "top", 0, "right", 2400, "bottom", 1080))), result);
        params = ReflectionHelpers.getField(surface, "params");
        assertEquals(2400, params.width);
        assertEquals(1080, params.height);
    }

    /** Returns actual view measurements, including after a configuration change. */
    @Test
    public void fillReportsMeasuredBoundsAfterRotation() {
        ReflectionHelpers.setField(surface, "configured", true);
        ReflectionHelpers.setField(surface, "attached", true);
        ReflectionHelpers.setField(surface, "fill", true);
        when(view.getWidth()).thenReturn(1080, 1080, 2400, 2400);
        when(view.getHeight()).thenReturn(2400, 2400, 1080, 1080);
        for (int[] size : new int[][] {{1080, 2400}, {2400, 1080}}) {
            MethodChannel.Result result = mock(MethodChannel.Result.class);
            child.onMethodCall(new MethodCall("getBounds", null), result);
            float density = RuntimeEnvironment.getApplication().getResources().getDisplayMetrics().density;
            verify(result).success(Map.of("x", 0.0f, "y", 0.0f,
                "width", size[0] / density, "height", size[1] / density));
        }
    }

    /** Prevents the owning main engine and unrelated engines from configuring a child's surface. */
    @Test
    public void otherEnginesCannotControlCurrentSurface() {
        for (FloatingWindowsPlugin plugin : new FloatingWindowsPlugin[] {owner, attach(mock(BinaryMessenger.class))}) {
            MethodChannel.Result result = mock(MethodChannel.Result.class);
            plugin.onMethodCall(new MethodCall("configure", Map.of("role", "floating_windows.window")), result);
            verify(result).error("FLOATING_WINDOW_ERROR", "Only an overlay engine can control its current surface", null);
            verify(result, never()).success(any());
        }
    }

    /** Keeps owner-only invocation and destruction inaccessible to the child or unrelated engines. */
    @Test
    public void foreignEnginesCannotInvokeOrDestroySurface() {
        for (FloatingWindowsPlugin plugin : new FloatingWindowsPlugin[] {child, attach(mock(BinaryMessenger.class))}) {
            for (String method : new String[] {"invoke", "destroy"}) {
                MethodChannel.Result result = mock(MethodChannel.Result.class);
                plugin.onMethodCall(new MethodCall(method, Map.of("id", "pet", "method", "ready")), result);
                verify(result).error(eq("FLOATING_WINDOW_ERROR"), anyString(), isNull());
                verify(result, never()).success(any());
                assertTrue(surfaces.containsKey("pet"));
            }
        }
    }

    /** Prevents semantics updates from targeting a parentless overlay after hiding it. */
    @Test
    public void hideDisconnectsEngineBeforeRemovingWindow() {
        ReflectionHelpers.setField(surface, "configured", true);
        ReflectionHelpers.setField(surface, "attached", true);
        MethodChannel.Result result = mock(MethodChannel.Result.class);

        child.onMethodCall(new MethodCall("hide", null), result);

        InOrder order = inOrder(view, manager);
        order.verify(view).detachFromFlutterEngine();
        order.verify(manager).removeViewImmediate(view);
        verify(result).success(null);
        verify(result, never()).error(anyString(), any(), any());
        assertFalse(ReflectionHelpers.<Boolean>getField(surface, "attached"));
        assertTrue(surfaces.containsKey("pet"));
        verify(engine, never()).destroy();
        verify(platformViews, never()).detach();
        verify(platformViews2, never()).detach();
    }

    /** Restores rendering and accessibility only after a hidden view regains its window parent. */
    @Test
    public void showReattachesEngineAfterAddingWindowAndKeepsRepeatedShowAttached() {
        ShadowSettings.setCanDrawOverlays(true);
        ReflectionHelpers.setField(surface, "configured", true);
        MethodChannel.Result shown = mock(MethodChannel.Result.class);

        child.onMethodCall(new MethodCall("show", null), shown);

        InOrder order = inOrder(manager, view, lifecycle);
        order.verify(manager).addView(eq(view), any(WindowManager.LayoutParams.class));
        order.verify(view).attachToFlutterEngine(engine);
        order.verify(lifecycle).appIsResumed();
        verify(shown).success(null);
        verify(shown, never()).error(anyString(), any(), any());
        assertTrue(ReflectionHelpers.<Boolean>getField(surface, "attached"));

        child.onMethodCall(new MethodCall("show", null), mock(MethodChannel.Result.class));
        verify(view, times(1)).attachToFlutterEngine(engine);
        verify(manager, times(1)).addView(eq(view), any(WindowManager.LayoutParams.class));
        verify(manager).updateViewLayout(eq(view), any(WindowManager.LayoutParams.class));
    }

    /** Keeps the accessibility delegate disconnected throughout window and engine destruction. */
    @Test
    public void destroyDisconnectsEngineBeforeRemovingWindowAndDestroyingEngine() {
        ReflectionHelpers.setField(surface, "attached", true);
        MethodChannel.Result result = mock(MethodChannel.Result.class);

        owner.onMethodCall(new MethodCall("destroy", Map.of("id", "pet")), result);
        shadowOf(Looper.getMainLooper()).idle();

        InOrder order = inOrder(view, manager, platformViews, platformViews2, engine);
        order.verify(view).detachFromFlutterEngine();
        order.verify(manager).removeViewImmediate(view);
        order.verify(platformViews).detach();
        order.verify(platformViews2).detach();
        order.verify(engine).destroy();
        verify(result).success(null);
        assertFalse(surfaces.containsKey("pet"));
    }
}
