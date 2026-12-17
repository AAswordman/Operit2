package app.operit.uiserver;

import app.operit.windowserver.IUiServer;

import android.content.Intent;
import android.os.Binder;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.os.ParcelFileDescriptor;
import android.system.Os;
import android.util.Log;
import java.io.File;
import java.lang.reflect.InvocationTargetException;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONObject;

/** Runs an uninstalled shell-owned window server with Binder control and direct Surfaces. */
public final class UiServerMain {
    private final Handler main = new Handler(Looper.getMainLooper());
    private final Map<Integer, DisplayWindow> windows = new LinkedHashMap<>();
    private final BitSet dockSlots = new BitSet();
    private final ShellContext context;
    private final DisplayInput input;
    private final ShellDisplayPower displayPower;
    private final int ownerUid;
    private volatile IBinder owner;
    private volatile boolean stopping;
    private final ExecutorService automationWorker = Executors.newSingleThreadExecutor();
    private final ExecutorService captureWorker = Executors.newSingleThreadExecutor();
    private ShellUiAutomation automation;
    private final IBinder.DeathRecipient death = () -> main.post(this::shutdown);

    /** Uses the existing Android Host's terminal identity implementation for Root launches. */
    private static native void restartAsShell(String[] arguments);

    /** Enters shell identity before starting Android framework and Binder services. */
    public static void main(String[] args) throws Exception {
        if (args.length != 4) throw new IllegalArgumentException("Expected owner UID, package, nonce and native library");
        if (Process.myUid() == 0) {
            System.load(args[3]);
            restartAsShell(new String[]{new File("/proc/self/exe").getCanonicalPath(), "/",
                    "app.operit.uiserver.UiServerMain", args[0], args[1], args[2], args[3]});
            throw new IllegalStateException("Shell process exec unexpectedly returned");
        }
        if (Process.myUid() != 2000 || Os.getgid() != 2000) throw new SecurityException("UI server requires uid/gid 2000");
        Process.class.getMethod("setArgV0", String.class).invoke(null, ShellContext.PROCESS_NAME);
        Looper.prepare();
        java.lang.reflect.Field mainLooper = Looper.class.getDeclaredField("sMainLooper");
        mainLooper.setAccessible(true);
        mainLooper.set(null, Looper.myLooper());
        UiServerMain server = new UiServerMain(Integer.parseInt(args[0]), args[1]);
        Bundle endpoint = new Bundle();
        endpoint.putBinder("server", server.binder);
        server.context.handoff(new Intent(args[1] + ".UI_SERVER_READY")
                .setPackage(args[1]).putExtra("nonce", args[2]).putExtra("endpoint", endpoint));
        server.main.postDelayed(() -> { if (server.owner == null) server.shutdown(); }, 15000);
        try { Looper.loop(); }
        catch (Throwable error) {
            Log.e("OperitUiServer", "Native window event loop failed", error);
            throw error;
        }
        finally {
            server.shutdown();
            File payload = new File(System.getenv("CLASSPATH"));
            File directory = payload.getParentFile();
            if (!payload.getName().equals("server.jar") || directory == null
                    || !directory.getParentFile().getCanonicalPath().equals("/data/local/tmp")
                    || !directory.getName().startsWith("operit-ui-")) {
                throw new SecurityException("Unexpected UI server deployment directory");
            }
            for (String name : new String[]{"server.jar", "server.b64", "server.log"}) {
                File file = new File(directory, name);
                if (file.exists() && !file.delete()) Log.w("OperitUiServer", "Cannot remove " + file);
            }
            if (!directory.delete()) Log.w("OperitUiServer", "Cannot remove " + directory);
        }
        System.exit(0);
    }

    /** Constructs framework and display input after shell identity is verified. */
    private UiServerMain(int ownerUid, String ownerPackage) throws Exception {
        this.ownerUid = ownerUid;
        context = ShellContext.create(ownerUid, ownerPackage);
        input = new DisplayInput();
        automation = new ShellUiAutomation(context, input);
        displayPower = new ShellDisplayPower(context, main);
    }

    private final IUiServer.Stub binder = new IUiServer.Stub() {
        /** Exposes the wire version only to the process that launched this server. */
        @Override public int getProtocolVersion() { checkCaller(); return 4; }

        /** Ties every window to one live Android Host Binder token. */
        @Override public void attach(IBinder token, IBinder windowSession) {
            checkCaller();
            CompletableFuture<JSONObject> attached = new CompletableFuture<>();
            main.post(() -> {
                try {
                    if (attached.isCancelled()) return;
                    if (stopping || owner != null || token == null) throw new IllegalStateException("UI server owner is unavailable");
                    context.attachWindowSession(windowSession);
                    token.linkToDeath(death, 0);
                    owner = token;
                    if (!attached.complete(new JSONObject())) shutdown();
                } catch (Exception error) { attached.completeExceptionally(error); }
            });
            await(attached);
        }

        /** Serializes control operations on the thread that owns the native Views. */
        @Override public String execute(String encoded) {
            checkCaller();
            CompletableFuture<JSONObject> result = new CompletableFuture<>();
            main.post(() -> {
                try {
                    if (result.isCancelled()) return;
                    if (stopping || owner == null || !owner.isBinderAlive()) throw new IllegalStateException("UI server owner disconnected");
                    dispatch(new JSONObject(encoded), result);
                } catch (Exception error) {
                    error.printStackTrace(System.err);
                    Log.e("OperitUiServer", "Native window request failed", error);
                    result.completeExceptionally(error);
                }
            });
            try { return new JSONObject().put("success", true).put("data", await(result)).toString(); }
            catch (Exception error) {
                try { return new JSONObject().put("success", false).put("error", error.toString()).toString(); }
                catch (Exception encodingError) { throw new IllegalStateException(encodingError); }
            }
        }

        /** Transfers a GPU consumer Surface through the existing private native Binder boundary. */
        @Override public void attachVideoSurface(String windowId, android.view.Surface surface) {
            checkCaller(); videoSurface(windowId, surface);
        }

        /** Detaches the exact display video consumer on explicit close or reader lease expiry. */
        @Override public void detachVideoSurface(String windowId) { checkCaller(); videoSurface(windowId, null); }

        /** Streams large semantic trees and screenshots outside the native window Looper. */
        @Override public ParcelFileDescriptor executeAutomation(String encoded) {
            checkCaller();
            if (stopping || owner == null || !owner.isBinderAlive()) throw new IllegalStateException("UI server owner disconnected");
            try {
                ParcelFileDescriptor[] pipe = ParcelFileDescriptor.createPipe();
                try {
                    JSONObject request = new JSONObject(encoded);
                    String operation = request.getString("operation");
                    ExecutorService worker = operation.equals("capture_surface") || operation.equals("capture_screenshot")
                            ? captureWorker : automationWorker;
                    main.post(() -> prepareAutomation(request, worker, pipe[1]));
                } catch (Exception error) {
                    try { pipe[0].close(); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
                    try { pipe[1].close(); } catch (Exception cleanup) { error.addSuppressed(cleanup); }
                    throw new IllegalStateException("Could not dispatch UI request", error);
                }
                return pipe[0];
            } catch (java.io.IOException error) { throw new IllegalStateException("Could not create UI response pipe", error); }
        }
    };

    /** Shares display readiness across still capture, hardware video and native input sessions. */
    private void prepareAutomation(JSONObject request, ExecutorService worker, ParcelFileDescriptor output) {
        String operation = request.optString("operation");
        String lease;
        switch (operation) {
            case "list_displays": case "release_surface_input": case "end_surface_control": case "end_ui_operation":
                lease = null; break;
            case "begin_surface_control": case "interact_surface": lease = "manual"; break;
            case "prepare_surface_video": case "check_surface_video": lease = "video"; break;
            case "capture_surface": case "list_windows": case "get_window_frame":
                lease = "read:" + java.util.UUID.randomUUID(); break;
            default: lease = "automation"; break;
        }
        Runnable execute = () -> respondAutomation(request, worker, output, lease, null);
        if (lease == null) execute.run();
        else displayPower.run(lease, execute,
                error -> respondAutomation(request, worker, output, lease, error));
    }

    /** Closes pending pipes when shutdown cancels readiness before an operation reaches its worker. */
    private void respondAutomation(JSONObject request, ExecutorService worker, ParcelFileDescriptor output, String lease, Exception error) {
        if (stopping) {
            try { output.close(); }
            catch (java.io.IOException cleanup) { Log.e("OperitUiServer", "Cancelled UI pipe cleanup failed", cleanup); }
            return;
        }
        if (error == null && "get_page_info".equals(request.optString("operation"))) {
            schedulePage(request, output, lease, SystemClock.uptimeMillis() + 1500);
            return;
        }
        worker.execute(() -> automationResponse(request, output, lease, error, null));
    }

    /** Keeps one read pending across an activity transition without blocking the worker or replaying input. */
    private void schedulePage(JSONObject request, ParcelFileDescriptor output, String lease, long deadline) {
        if (stopping) {
            try { output.close(); }
            catch (java.io.IOException e) { Log.e("OperitUiServer", "Window read cleanup failed", e); }
            return;
        }
        automationWorker.execute(() -> {
            try {
                JSONObject page = automation.pageSnapshot(request.getJSONObject("parameters"));
                if (page == null) {
                    if (SystemClock.uptimeMillis() >= deadline)
                        throw new IllegalStateException("The selected Android display has no accessible application window");
                    main.postDelayed(() -> schedulePage(request, output, lease, deadline), 32);
                    return;
                }
                automationResponse(request, output, lease, null, page);
            } catch (Exception e) {
                automationResponse(request, output, lease, e, null);
            }
        });
    }

    /** Writes one streamed response and ends exactly the power lease owned by that operation. */
    private void automationResponse(JSONObject request, ParcelFileDescriptor output, String lease, Exception preparationError, JSONObject page) {
        String operation = request.optString("operation");
        boolean succeeded = false;
        try (java.io.Writer writer = new java.io.OutputStreamWriter(
                new ParcelFileDescriptor.AutoCloseOutputStream(output), java.nio.charset.StandardCharsets.UTF_8)) {
            JSONObject response;
            try {
                if (preparationError != null) throw preparationError;
                JSONObject data = operation.equals("get_page_info") ? page : automation.execute(request);
                response = new JSONObject().put("success", true).put("data", data);
                succeeded = true;
            } catch (Exception error) {
                Log.e("OperitUiServer", "Privileged UI operation failed", error);
                Throwable cause = error;
                while (cause instanceof InvocationTargetException && cause.getCause() != null) cause = cause.getCause();
                response = new JSONObject().put("success", false).put("error", cause.toString());
            }
            writer.write(response.toString());
        } catch (Exception error) { Log.e("OperitUiServer", "UI response pipe failed", error); }
        finally {
            boolean failed = !succeeded;
            main.post(() -> {
                if (lease != null && lease.startsWith("read:")) displayPower.release(lease);
                if (operation.equals("end_surface_control") || failed && operation.equals("begin_surface_control")) displayPower.release("manual");
                if (operation.equals("end_ui_operation")) displayPower.release("automation");
                if (failed && operation.equals("prepare_surface_video")) displayPower.release("video");
            });
        }
    }

    /** Serializes native display mirroring with creation and destruction of its source window. */
    private void videoSurface(String windowId, android.view.Surface surface) {
        CompletableFuture<JSONObject> result = new CompletableFuture<>();
        main.post(() -> {
            try {
                if (result.isCancelled()) { if (surface != null) surface.release(); return; }
                if (stopping || owner == null || !owner.isBinderAlive()) throw new IllegalStateException("UI server owner disconnected");
                DisplayWindow selected = null;
                for (DisplayWindow candidate : windows.values()) if (candidate.windowId.equals(windowId)) { selected = candidate; break; }
                if (selected == null) {
                    if (surface == null) automation.detachVideoSurface(windowId); else automation.attachVideoSurface(windowId, surface);
                    if (surface == null) displayPower.release("video");
                    if (!result.complete(new JSONObject()) && surface != null) automation.detachVideoSurface(windowId);
                } else {
                    if (surface == null) selected.detachVideoSurface(); else selected.attachVideoSurface(surface);
                    if (!result.complete(new JSONObject()) && surface != null) selected.detachVideoSurface();
                }
            } catch (Exception error) {
                if (surface != null) surface.release(); result.completeExceptionally(error);
            }
        });
        await(result);
    }

    /** Rejects callers from other application UIDs even if they obtain the Binder. */
    private void checkCaller() {
        if (Binder.getCallingUid() != ownerUid) throw new SecurityException("UI server belongs to another Host");
    }

    /** Bounds Binder waits and cancels pending creation before reporting a timeout. */
    private static JSONObject await(CompletableFuture<JSONObject> result) {
        try { return result.get(10, TimeUnit.SECONDS); }
        catch (Exception error) {
            result.cancel(false);
            if (error instanceof InterruptedException) Thread.currentThread().interrupt();
            Throwable cause = error;
            while ((cause instanceof ExecutionException || cause instanceof InvocationTargetException) && cause.getCause() != null) {
                cause = cause.getCause();
            }
            throw new IllegalStateException("UI server operation failed: " + cause, cause);
        }
    }

    /** Handles only native Android transport operations behind the unified Host boundary. */
    private void dispatch(JSONObject request, CompletableFuture<JSONObject> result) throws Exception {
        String operation = request.getString("operation");
        if (operation.equals("launch")) {
            displayPower.run("windows", () -> {
                try { launchWindow(request, result); }
                catch (Exception error) { result.completeExceptionally(error); if (windows.isEmpty()) displayPower.release("windows"); }
            }, error -> { result.completeExceptionally(error); if (windows.isEmpty()) displayPower.release("windows"); });
            return;
        }
        if (operation.equals("windows")) {
            JSONArray entries = new JSONArray();
            for (DisplayWindow window : windows.values()) entries.put(window.describe());
            result.complete(new JSONObject().put("windows", entries));
            return;
        }
        if (operation.equals("close_windows")) {
            for (DisplayWindow window : new ArrayList<>(windows.values())) window.close();
            displayPower.release("windows");
            displayPower.release("automation");
        } else if (operation.equals("close_package")) {
            for (DisplayWindow window : new ArrayList<>(windows.values())) {
                if (window.packageName.equals(request.getString("packageName"))) window.close();
            }
        } else if (operation.equals("shutdown")) {
            shutdown();
        } else {
            String windowId = request.getString("windowId");
            DisplayWindow window = null;
            for (DisplayWindow candidate : windows.values()) {
                if (candidate.windowId.equals(windowId)) { window = candidate; break; }
            }
            if (window == null) throw new IllegalStateException("Selected Android window has closed; refresh list_windows");
            if (operation.equals("focus")) window.raise();
            else if (operation.equals("key")) {
                String key = request.getString("key").toUpperCase(java.util.Locale.ROOT);
                input.key(window.displayId(), android.view.KeyEvent.keyCodeFromString(
                        key.startsWith("KEYCODE_") ? key : "KEYCODE_" + key));
            } else throw new IllegalArgumentException("Unknown UI server operation: " + operation);
        }
        result.complete(new JSONObject());
    }

    /** Launches the hosted application after preparing the primary display's logical state. */
    private void launchWindow(JSONObject request, CompletableFuture<JSONObject> result) throws Exception {
        if (stopping || result.isCancelled()) { if (windows.isEmpty()) displayPower.release("windows"); return; }
        String component = request.getString("component");
        String packageName = android.content.ComponentName.unflattenFromString(component).getPackageName();
        for (DisplayWindow window : windows.values()) {
            if (window.packageName.equals(packageName)) {
                window.launch(component);
                result.complete(window.describe());
                return;
            }
        }
        DisplayWindow window = new DisplayWindow(context, input, component, result, id -> {
            windows.remove(id);
            if (windows.isEmpty()) displayPower.release("windows");
        }, dockSlots, this::bringToFront);
        window.open(() -> windows.put(window.displayId(), window));
    }

    /** Preserves the current Surface whenever the requested window is already on top. */
    private void bringToFront(DisplayWindow window) {
        DisplayWindow front = null;
        for (DisplayWindow candidate : windows.values()) front = candidate;
        if (front == window) return;
        window.restack();
        windows.remove(window.displayId());
        windows.put(window.displayId(), window);
    }

    /** Releases every Surface and display when the owning Android Host disconnects. */
    private void shutdown() {
        if (stopping) return;
        stopping = true;
        automation.requestStop();
        try { automation.closeVideoSurfaces(); }
        catch (Exception error) { Log.e("OperitUiServer", "Shell video cleanup failed", error); }
        captureWorker.shutdownNow();
        automationWorker.execute(() -> {
            try { automation.close(); }
            catch (Exception error) { Log.e("OperitUiServer", "Privileged UI cleanup failed", error); }
            finally { main.post(this::finishShutdown); }
        });
        automationWorker.shutdown();
    }

    /** Destroys native windows and restores panel power after the input worker has finished cleanup. */
    private void finishShutdown() {
        for (DisplayWindow window : new ArrayList<>(windows.values())) {
            try { window.close(); }
            catch (Exception error) { Log.e("OperitUiServer", "Window cleanup failed", error); }
        }
        try { context.closeProviders(); }
        catch (Exception error) { Log.e("OperitUiServer", "Shell provider cleanup failed", error); }
        if (owner != null) owner.unlinkToDeath(death, 0);
        displayPower.close(() -> Looper.getMainLooper().quitSafely());
    }
}
