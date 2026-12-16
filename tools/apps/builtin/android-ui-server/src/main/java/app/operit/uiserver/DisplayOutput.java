package app.operit.uiserver;

import android.graphics.ImageFormat;
import android.hardware.HardwareBuffer;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.view.Surface;
import android.view.SurfaceControl;

/** Owns a permanent GPU consumer and an optional compositor preview for one hosted display. */
final class DisplayOutput implements AutoCloseable {
    private final ImageReader buffers;
    private SurfaceControl preview;
    private boolean closed;

    /** Keeps a valid display output even while Android destroys or hides the physical preview. */
    DisplayOutput(int width, int height, Handler main) {
        buffers = ImageReader.newInstance(width, height, ImageFormat.PRIVATE, 2, HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE);
        buffers.setOnImageAvailableListener(this::discardFrame, main);
    }

    /** Returns the single producer Surface retained until the hosted application closes. */
    Surface surface() { return buffers.getSurface(); }

    /** Returns GPU buffers to the compositor without accessing or copying their pixels. */
    private void discardFrame(ImageReader source) {
        if (closed) return;
        Image image = source.acquireLatestImage();
        if (image != null) image.close();
    }

    /** Parents an exact display-layer mirror under the SurfaceView's independently managed control. */
    void attachPreview(int displayId, SurfaceControl parent) throws Exception {
        detachPreview();
        SurfaceControl mirror = SurfaceControl.class.getConstructor().newInstance();
        try {
            Object manager = Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowManagerService").invoke(null);
            boolean mirrored = (Boolean) Class.forName("android.view.IWindowManager")
                    .getMethod("mirrorDisplay", int.class, SurfaceControl.class).invoke(manager, displayId, mirror);
            if (!mirrored) throw new IllegalStateException("Android rejected the hosted display preview");
            try (SurfaceControl.Transaction transaction = new SurfaceControl.Transaction()) {
                transaction.reparent(mirror, parent).setVisibility(mirror, true).apply();
            }
            preview = mirror;
        } finally { if (preview != mirror) mirror.release(); }
    }

    /** Removes only the preview, preserving the display's GPU output, tasks, capture and input. */
    void detachPreview() {
        if (preview == null) return;
        SurfaceControl removing = preview;
        preview = null;
        try (SurfaceControl.Transaction transaction = new SurfaceControl.Transaction()) {
            transaction.reparent(removing, null).apply();
        } finally { removing.release(); }
    }

    /** Releases preview layers and GPU buffers after their virtual display has been destroyed. */
    @Override public void close() {
        closed = true;
        try { detachPreview(); }
        finally { buffers.setOnImageAvailableListener(null, null); buffers.close(); }
    }
}
