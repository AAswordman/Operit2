package app.operit.uiserver;

import android.content.Context;
import android.graphics.Rect;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.os.Build;
import android.os.IBinder;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.Surface;
import android.view.SurfaceControl;

/** Sends one shell-authorized display directly to a GPU consumer without MediaProjection. */
final class ShellDisplayMirror implements AutoCloseable {
    private VirtualDisplay virtualDisplay;
    private AutoCloseable compositorDisplay;
    private Surface surface;

    /** Selects the system-version capture API before allocation and preserves the exact display. */
    ShellDisplayMirror(Context context, int displayId, int width, int height, Surface output) throws Exception {
        if (output == null || !output.isValid()) throw new IllegalArgumentException("The capture Surface is invalid");
        surface = output;
        try {
            DisplayManager displays = context.getSystemService(DisplayManager.class);
            Display screen = displays.getDisplay(displayId);
            if (screen == null) throw new IllegalStateException("The captured Android display has closed");
            DisplayMetrics metrics = new DisplayMetrics(); screen.getRealMetrics(metrics);
            if (metrics.widthPixels != width || metrics.heightPixels != height)
                throw new IllegalStateException("The captured display changed size; reopen device video");
            if (Build.VERSION.SDK_INT >= 31) {
                Class<?> builderType = Class.forName("android.hardware.display.VirtualDisplayConfig$Builder");
                Object builder = builderType.getConstructor(String.class, int.class, int.class, int.class)
                        .newInstance("Operit shell video", width, height, metrics.densityDpi);
                builderType.getMethod("setSurface", Surface.class).invoke(builder, output);
                builderType.getMethod("setFlags", int.class).invoke(builder, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR);
                builderType.getMethod("setDisplayIdToMirror", int.class).invoke(builder, displayId);
                builderType.getMethod("setWindowManagerMirroringEnabled", boolean.class).invoke(builder, false);
                Object config = builderType.getMethod("build").invoke(builder);
                virtualDisplay = (VirtualDisplay) DisplayManager.class.getMethod("createVirtualDisplay", config.getClass())
                        .invoke(displays, config);
                if (virtualDisplay == null) throw new IllegalStateException("Android rejected shell display mirroring");
            } else {
                int rotation = screen.getRotation();
                Rect source = (rotation & 1) == 0 ? new Rect(0, 0, width, height) : new Rect(0, 0, height, width);
                compositorDisplay = projectLayerStack(screen, output, rotation, source, new Rect(0, 0, width, height));
            }
        } catch (Exception error) {
            try { close(); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
            throw error;
        }
    }

    /** Projects an exact logical display onto a non-secure consumer without registering another input display. */
    static AutoCloseable projectLayerStack(Display screen, Surface output, int rotation, Rect source, Rect destination) throws Exception {
        int stack = (Integer) Display.class.getMethod("getLayerStack").invoke(screen);
        IBinder token = (IBinder) SurfaceControl.class.getMethod("createDisplay", String.class, boolean.class)
                .invoke(null, "Operit display capture", false);
        if (token == null) throw new IllegalStateException("Android rejected compositor display creation");
        AutoCloseable display = () -> SurfaceControl.class.getMethod("destroyDisplay", IBinder.class).invoke(null, token);
        try (SurfaceControl.Transaction transaction = new SurfaceControl.Transaction()) {
            Class<?> type = SurfaceControl.Transaction.class;
            type.getMethod("setDisplaySurface", IBinder.class, Surface.class).invoke(transaction, token, output);
            type.getMethod("setDisplayProjection", IBinder.class, int.class, Rect.class, Rect.class)
                    .invoke(transaction, token, rotation, source, destination);
            type.getMethod("setDisplayLayerStack", IBinder.class, int.class).invoke(transaction, token, stack);
            transaction.apply();
        } catch (Exception error) {
            try { display.close(); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
            throw error;
        }
        return display;
    }

    /** Identifies the output-only mirror so display discovery never offers it as an input. */
    int outputDisplayId() { return virtualDisplay == null ? Display.INVALID_DISPLAY : virtualDisplay.getDisplay().getDisplayId(); }

    /** Releases compositor resources before releasing the transferred consumer Surface. */
    @Override public void close() throws Exception {
        try {
            if (virtualDisplay != null) { virtualDisplay.release(); virtualDisplay = null; }
            if (compositorDisplay != null) {
                AutoCloseable display = compositorDisplay; compositorDisplay = null;
                display.close();
            }
        } finally { if (surface != null) { surface.release(); surface = null; } }
    }
}
