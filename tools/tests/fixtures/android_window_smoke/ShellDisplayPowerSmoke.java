package app.operit.uiserver;

import android.content.Context;
import android.app.ActivityOptions;
import android.content.ComponentName;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.PixelFormat;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Base64;
import android.util.DisplayMetrics;
import android.view.Display;
import android.view.KeyEvent;
import android.view.SurfaceControl;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/** Device-only regression for primary capture, input and visible display wake-up. */
public final class ShellDisplayPowerSmoke {
    private static final ExecutorService worker = Executors.newSingleThreadExecutor();
    private static final JSONObject evidence = new JSONObject();
    private static ShellDisplayPower session;
    private static ShellUiAutomation automation;
    private static Handler main;
    private static PowerManager power;
    private static ShellContext context;
    private static VirtualDisplay virtual;
    private static DisplayOutput virtualOutput;
    private static PowerManager.WakeLock virtualAwake;
    private static boolean finishing;
    private static java.io.File evidenceDirectory;
    private static ImageReader videoFrames;
    private static ShellDisplayMirror videoMirror;

    /** Runs the real shell session without installing or replacing the user's application. */
    public static void main(String[] args) throws Exception {
        Looper.prepare();
        java.lang.reflect.Field mainLooper = Looper.class.getDeclaredField("sMainLooper");
        mainLooper.setAccessible(true);
        mainLooper.set(null, Looper.myLooper());
        main = new Handler(Looper.myLooper());
        context = ShellContext.create(2000, "com.android.shell");
        power = context.getSystemService(PowerManager.class);
        boolean startAwake = args.length > 0 && args[0].equals("awake");
        if (power.isInteractive() != startAwake) throw new IllegalStateException("Unexpected initial display state");
        evidenceDirectory = new java.io.File(args[1]);
        if (!evidenceDirectory.isDirectory()) throw new IllegalStateException("Missing evidence directory");
        evidence.put("startedAwake", startAwake);
        session = new ShellDisplayPower(context, main);
        DisplayInput input = new DisplayInput();
        automation = new ShellUiAutomation(context, input);
        main.postDelayed(() -> finish(new IllegalStateException("Display-power regression timed out")), 20000);
        session.run("video", () -> main.postDelayed(() -> worker.execute(() ->
                capture(0, "primary-start", "firstScreenshotColors", () -> {
                    input.key(0, KeyEvent.KEYCODE_TAB);
                    evidence.put("primaryInputAccepted", true);
                    automation.execute(new JSONObject().put("operation", "tap").put("parameters",
                            new JSONObject().put("x", 300).put("y", 500)));
                    main.postDelayed(() -> worker.execute(() -> {
                        try {
                            checkTap(0);
                            evidence.put("primaryTapReachedActivity", true);
                            main.post(ShellDisplayPowerSmoke::checkVideoMirror);
                        } catch (Exception error) { main.post(() -> finish(error)); }
                    }), 300);
                })), 400), ShellDisplayPowerSmoke::finish);
        Looper.loop();
        worker.shutdownNow();
        System.exit(evidence.optBoolean("passed") ? 0 : 1);
    }

    /** Checks actual native remote-video mirror pixels while honoring the physical panel's state. */
    private static void checkVideoMirror() {
        try {
            DisplayMetrics metrics = new DisplayMetrics();
            context.getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(metrics);
            videoFrames = ImageReader.newInstance(metrics.widthPixels, metrics.heightPixels, PixelFormat.RGBA_8888, 3);
            videoFrames.setOnImageAvailableListener(reader -> {
                try (Image image = reader.acquireLatestImage()) {
                    if (image == null) return;
                    Image.Plane plane = image.getPlanes()[0];
                    java.nio.ByteBuffer pixels = plane.getBuffer();
                    Set<Integer> colors = new HashSet<>();
                    for (int y = 0; y < image.getHeight(); y += 16)
                        for (int x = 0; x < image.getWidth(); x += 16)
                            colors.add(pixels.getInt(y * plane.getRowStride() + x * plane.getPixelStride()));
                    if (colors.size() <= 3) return;
                    evidence.put("primaryVideoMirrorColors", colors.size());
                    main.post(() -> {
                        try {
                            closeVideoMirror();
                            session.run("manual", () -> {
                                session.release("video");
                                openHeadless();
                            }, ShellDisplayPowerSmoke::finish);
                        } catch (Exception error) { finish(error); }
                    });
                    reader.setOnImageAvailableListener(null, null);
                } catch (Exception error) { finish(error); }
            }, main);
            videoMirror = new ShellDisplayMirror(context, 0, metrics.widthPixels, metrics.heightPixels, videoFrames.getSurface());
        } catch (Exception error) { finish(error); }
    }

    /** Releases the real remote mirror and its test consumer separately from the display-power lease. */
    private static void closeVideoMirror() throws Exception {
        try { if (videoMirror != null) { videoMirror.close(); videoMirror = null; } }
        finally { if (videoFrames != null) { videoFrames.close(); videoFrames = null; } }
    }

    /** Continues the device regression on the worker after an asynchronous capture. */
    private interface AfterCapture { void run() throws Exception; }

    /** Checks display power and delivers the same capture result used by the production endpoint. */
    private static void capture(int display, String name, String key, AfterCapture next) {
        try {
            Process compositor = new ProcessBuilder("dumpsys", "SurfaceFlinger").start();
            String dump = new String(compositor.getInputStream().readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
            String expected = "powerMode=On";
            if (compositor.waitFor() != 0 || dump.lines().noneMatch(line -> line.trim().equals(expected)))
                throw new IllegalStateException("Unexpected physical panel power during capture: " + expected);
            evidence.put("physicalPanelOn", true);
            JSONObject request = new JSONObject().put("operation", "capture_screenshot")
                    .put("parameters", new JSONObject().put("display_id", display));
            automation.capture(request, worker, null, (frame, failure) -> {
                try {
                    if (failure != null) throw failure;
                    evidence.put(key, verifyFrame(frame, name));
                    next.run();
                } catch (Exception error) { main.post(() -> finish(error)); }
            });
        } catch (Exception error) { main.post(() -> finish(error)); }
    }

    /** Verifies real compositor output instead of treating successful encoding of black pixels as success. */
    private static int verifyFrame(JSONObject frame, String name) throws Exception {
        byte[] bytes = Base64.decode(frame.getString("pngBase64"), Base64.NO_WRAP);
        try (java.io.FileOutputStream output = new java.io.FileOutputStream(new java.io.File(evidenceDirectory, name + ".png"))) {
            output.write(bytes);
        }
        Bitmap image = BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
        if (image == null) throw new IllegalStateException("No primary screenshot");
        Set<Integer> colors = new HashSet<>();
        try {
            for (int y = 0; y < image.getHeight(); y += 24)
                for (int x = 0; x < image.getWidth(); x += 24) colors.add(image.getPixel(x, y));
        } finally { image.recycle(); }
        if (colors.size() <= 3) throw new IllegalStateException("Primary screenshot is blank: " + colors.size());
        return colors.size();
    }

    /** Exercises the production headless-display contract without any floating preview Surface. */
    private static void openHeadless() {
        try {
            int flags = DisplayManager.VIRTUAL_DISPLAY_FLAG_PUBLIC | DisplayManager.VIRTUAL_DISPLAY_FLAG_OWN_CONTENT_ONLY
                    | (1 << 6) | (1 << 8) | (1 << 10);
            if (Build.VERSION.SDK_INT >= 33) flags |= (1 << 11) | (1 << 12) | (1 << 13);
            if (Build.VERSION.SDK_INT >= 34) flags |= 1 << 14;
            virtualOutput = new DisplayOutput(480, 720, main);
            virtual = context.getSystemService(DisplayManager.class)
                    .createVirtualDisplay("Operit headless regression", 480, 720, 240, virtualOutput.surface(), flags);
            if (virtual == null) throw new IllegalStateException("No headless display");
            int id = virtual.getDisplay().getDisplayId();
            if (Build.VERSION.SDK_INT >= 33) {
                virtualAwake = (PowerManager.WakeLock) PowerManager.class.getMethod("newWakeLock", int.class, String.class, int.class)
                        .invoke(power, PowerManager.SCREEN_BRIGHT_WAKE_LOCK | PowerManager.ACQUIRE_CAUSES_WAKEUP, "Operit:headless-test", id);
                virtualAwake.acquire();
            }
            Intent activity = new Intent(Intent.ACTION_MAIN).setComponent(new ComponentName("app.operit.windowsmoke", "app.operit.windowsmoke.SmokeActivity"))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_MULTIPLE_TASK);
            context.launch(activity, ActivityOptions.makeBasic().setLaunchDisplayId(id).toBundle());
            main.postDelayed(() -> worker.execute(() ->
                    capture(id, "headless-start", "headlessScreenshotColors", () -> {
                        Process clear = new ProcessBuilder("run-as", "app.operit.windowsmoke", "rm", "-f", "files/background-clicks").start();
                        if (clear.waitFor() != 0) throw new IllegalStateException("Cannot reset the test activity click record");
                        automation.execute(new JSONObject().put("operation", "tap").put("parameters",
                                new JSONObject().put("display_id", id).put("x", 240).put("y", 360)));
                        main.postDelayed(() -> worker.execute(ShellDisplayPowerSmoke::checkHeadlessInput), 250);
                    })), 1000);
        } catch (Exception error) { finish(error); }
    }

    /** Confirms injected touches reached the real activity while its physical preview is absent. */
    private static void checkHeadlessInput() {
        try {
            checkTap(virtual.getDisplay().getDisplayId());
            evidence.put("headlessTapReachedActivity", true);
            main.post(() -> {
                try {
                    SurfaceControl.Builder builder = new SurfaceControl.Builder().setName("Operit preview regression");
                    SurfaceControl.Builder.class.getMethod("setContainerLayer").invoke(builder);
                    SurfaceControl parent = builder.build();
                    try {
                        virtualOutput.attachPreview(virtual.getDisplay().getDisplayId(), parent);
                        virtualOutput.detachPreview();
                        evidence.put("previewMirrorAttachedAndDetached", true);
                    } finally { parent.release(); }
                    sleepAgain();
                } catch (Exception error) { finish(error); }
            });
        } catch (Exception error) { main.post(() -> finish(error)); }
    }

    /** Reads the activity's freshly reset click record instead of trusting injection acceptance. */
    private static void checkTap(int display) throws Exception {
        Process result = new ProcessBuilder("run-as", "app.operit.windowsmoke", "cat", "files/background-clicks").start();
        String clicks = new String(result.getInputStream().readAllBytes(), java.nio.charset.StandardCharsets.UTF_8).trim();
        if (result.waitFor() != 0 || Integer.parseInt(clicks) < 1)
            throw new IllegalStateException("Tap did not reach test activity on display " + display + ": " + clicks);
    }

    /** Simulates another system sleep while a second independent session still owns the display. */
    private static void sleepAgain() {
        try {
            if (!power.isInteractive()) throw new IllegalStateException("Closing video interrupted manual control");
            evidence.put("manualSurvivedVideoClose", true);
            PowerManager.class.getMethod("goToSleep", long.class, int.class, int.class)
                    .invoke(power, SystemClock.uptimeMillis(), 0, 0);
            main.postDelayed(() -> session.run("manual", () -> worker.execute(() ->
                    capture(0, "primary-after-sleep", "afterSleepScreenshotColors", () ->
                            capture(virtual.getDisplay().getDisplayId(), "headless-after-sleep", "headlessAfterSleepColors",
                                    () -> main.post(() -> finish(null))))), ShellDisplayPowerSmoke::finish), 1000);
        } catch (Exception error) { finish(error); }
    }

    /** Releases all session resources before reporting or propagating a device failure. */
    private static void finish(Exception error) {
        if (finishing) return;
        finishing = true;
        try { closeVideoMirror(); }
        catch (Exception cleanup) { cleanup.printStackTrace(); }
        if (virtualAwake != null) virtualAwake.release();
        if (virtual != null) virtual.release();
        if (virtualOutput != null) virtualOutput.close();
        session.close(() -> main.postDelayed(() -> report(error), 500));
    }

    /** Verify that closing the last session does not put the device to sleep. */
    private static void report(Exception error) {
        try {
            evidence.put("interactiveAfterClose", power.isInteractive());
            evidence.put("passed", error == null && power.isInteractive());
            if (error != null) evidence.put("error", error.toString());
            System.out.println("DISPLAY_POWER_SMOKE: " + evidence);
        } catch (Exception encoding) { encoding.printStackTrace(); }
        Looper.myLooper().quitSafely();
    }
}
