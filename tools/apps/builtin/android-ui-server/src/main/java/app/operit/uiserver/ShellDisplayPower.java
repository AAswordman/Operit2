package app.operit.uiserver;

import android.annotation.SuppressLint;
import android.app.KeyguardManager;
import android.content.Context;
import android.hardware.display.DisplayManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;
import android.view.Display;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;

/** Keeps Android interactive behind a powered-off physical panel for live shell UI sessions. */
final class ShellDisplayPower implements DisplayManager.DisplayListener {
    private final Context context;
    private final Handler main;
    private final DisplayManager displays;
    private final PowerManager power;
    private final Set<String> leases = new HashSet<>();
    private final List<Runnable> ready = new ArrayList<>();
    private final List<Consumer<Exception>> failures = new ArrayList<>();
    private final Runnable poll = this::advance;
    private PowerManager.WakeLock awake;
    private IBinder panel;
    private Method panelPower;
    private long deadline;
    private boolean dark, waking, restoring, dismissed, closed;
    private Exception failure;
    private Runnable stopped;

    /** Receives display transitions on the same Looper as native windows and session ownership. */
    ShellDisplayPower(Context context, Handler main) {
        this.context = context;
        this.main = main;
        displays = context.getSystemService(DisplayManager.class);
        power = context.getSystemService(PowerManager.class);
        displays.registerDisplayListener(this, main);
    }

    /** Defers work until Android is interactive, without blocking the native window Looper. */
    void run(String lease, Runnable operation, Consumer<Exception> rejected) {
        if (closed) { rejected.accept(new IllegalStateException("Android display session has ended")); return; }
        if (failure != null) { rejected.accept(failure); return; }
        leases.add(lease);
        if (ready.isEmpty() && !waking && !restoring) deadline = SystemClock.uptimeMillis() + 5000;
        ready.add(operation);
        failures.add(rejected);
        advance();
    }

    /** Releases one owner while preserving other video, manual-control and automation sessions. */
    void release(String lease) {
        leases.remove(lease);
        if (leases.isEmpty() && dark && !restoring) restore();
        if (leases.isEmpty() && !dark) failure = null;
    }

    /** Wakes Android's logical display while keeping its physical output independently powered off. */
    // The ui-server runs from a privileged shell context where hidden-API
    // enforcement does not apply, so the guarded reflective bootstrap of
    // android_servers stays intentional on API 35+ targets.
    @SuppressLint("BlockedPrivateApi")
    private void enterDark() throws Exception {
        if (panel == null) {
            Display primary = displays.getDisplay(Display.DEFAULT_DISPLAY);
            Object address = Display.class.getMethod("getAddress").invoke(primary);
            long physicalId = (Long) address.getClass().getMethod("getPhysicalDisplayId").invoke(address);
            Class<?> control = Class.forName("android.view.SurfaceControl");
            Class<?> tokens = control;
            if (Build.VERSION.SDK_INT >= 34) {
                ClassLoader loader = (ClassLoader) Class.forName("com.android.internal.os.ClassLoaderFactory")
                        .getDeclaredMethod("createClassLoader", String.class, String.class, String.class,
                                ClassLoader.class, int.class, boolean.class, String.class)
                        .invoke(null, System.getenv("SYSTEMSERVERCLASSPATH"), null, null,
                                ClassLoader.getSystemClassLoader(), 0, true, null);
                tokens = loader.loadClass("com.android.server.display.DisplayControl");
                Method load = Runtime.class.getDeclaredMethod("loadLibrary0", Class.class, String.class);
                load.setAccessible(true);
                load.invoke(Runtime.getRuntime(), tokens, "android_servers");
            }
            panel = (IBinder) tokens.getMethod("getPhysicalDisplayToken", long.class).invoke(null, physicalId);
            if (panel == null) throw new IllegalStateException("Android has no physical primary display token");
            panelPower = control.getMethod("setDisplayPowerMode", IBinder.class, int.class);
        }
        dark = true;
        waking = true;
        dismissed = false;
        deadline = SystemClock.uptimeMillis() + 5000;
        setPanelPower(0);
        if (awake == null) {
            awake = power.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK | PowerManager.ACQUIRE_CAUSES_WAKEUP,
                    "Operit:screen-off-ui");
            awake.acquire();
        } else {
            PowerManager.class.getMethod("wakeUp", long.class, int.class, String.class)
                    .invoke(power, SystemClock.uptimeMillis(), 2, "Operit:screen-off-ui");
        }
        setPanelPower(0);
    }

    /** Advances wake, keyguard and cleanup transitions through scheduled callbacks. */
    private void advance() {
        main.removeCallbacks(poll);
        try {
            Display primary = displays.getDisplay(Display.DEFAULT_DISPLAY);
            if (primary == null) throw new IllegalStateException("Android primary display has closed");
            if (restoring) {
                if (primary.getState() == Display.STATE_OFF) {
                    setPanelPower(2);
                    dark = false;
                    restoring = false;
                    waking = false;
                    if (leases.isEmpty()) failure = null;
                    if (closed) { stopped.run(); return; }
                } else { schedule(); return; }
            }
            if (closed || leases.isEmpty() || failure != null) return;
            if (!power.isInteractive() || primary.getState() == Display.STATE_OFF
                    || primary.getState() == Display.STATE_DOZE || primary.getState() == Display.STATE_DOZE_SUSPEND) {
                if (!waking) enterDark();
                schedule();
                return;
            }
            if (primary.getState() != Display.STATE_ON) { schedule(); return; }
            if (dark && waking) setPanelPower(0);
            waking = false;
            KeyguardManager keyguard = context.getSystemService(KeyguardManager.class);
            if (dark && keyguard.isKeyguardLocked() && !keyguard.isKeyguardSecure()) {
                if (!dismissed) {
                    Object manager = Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowManagerService").invoke(null);
                    Class.forName("android.view.IWindowManager").getMethod("dismissKeyguard",
                            Class.forName("com.android.internal.policy.IKeyguardDismissCallback"), CharSequence.class)
                            .invoke(manager, null, null);
                    dismissed = true;
                }
                schedule();
                return;
            }
            List<Runnable> operations = new ArrayList<>(ready);
            ready.clear();
            failures.clear();
            for (Runnable operation : operations) operation.run();
        } catch (Exception error) { fail(error); }
    }

    /** Bounds asynchronous platform transitions without sleeping a Binder or window thread. */
    private void schedule() throws Exception {
        if (SystemClock.uptimeMillis() >= deadline) throw new IllegalStateException("Android did not finish the display power transition");
        main.postDelayed(poll, 32);
    }

    /** Records a platform failure and rejects pending work instead of returning a black success frame. */
    private void fail(Exception error) {
        failure = error;
        Log.e("OperitUiServer", "Screen-off UI session failed", error);
        List<Consumer<Exception>> rejected = new ArrayList<>(failures);
        ready.clear();
        failures.clear();
        for (Consumer<Exception> callback : rejected) callback.accept(error);
        if (restoring) {
            try { setPanelPower(2); }
            catch (Exception cleanup) { error.addSuppressed(cleanup); }
            restoring = false;
            dark = false;
            if (closed) stopped.run();
        } else if (dark) restore();
    }

    /** Applies compositor power to the primary physical panel, leaving Android's display state intact. */
    private void setPanelPower(int mode) throws Exception { panelPower.invoke(null, panel, mode); }

    /** Returns an originally dark device to sleep before restoring normal physical power management. */
    private void restore() {
        restoring = true;
        deadline = SystemClock.uptimeMillis() + 5000;
        try {
            if (awake != null) { awake.release(); awake = null; }
            PowerManager.class.getMethod("goToSleep", long.class, int.class, int.class)
                    .invoke(power, SystemClock.uptimeMillis(), 0, 0);
            advance();
        } catch (Exception error) { fail(error); }
    }

    /** Keeps a physical power-button sleep from disabling a live remote session. */
    @Override public void onDisplayChanged(int id) {
        if (id != Display.DEFAULT_DISPLAY || failure != null || leases.isEmpty() && !restoring) return;
        try {
            Display primary = displays.getDisplay(id);
            if (dark && !restoring && primary != null && primary.getState() == Display.STATE_ON) setPanelPower(0);
            advance();
        } catch (Exception error) { fail(error); }
    }

    /** Leaves unrelated secondary display discovery to the automation endpoint. */
    @Override public void onDisplayAdded(int id) { }

    /** Lets the next readiness check report loss of the exact primary display. */
    @Override public void onDisplayRemoved(int id) { onDisplayChanged(id); }

    /** Finishes power restoration before the shell process quits its main Looper. */
    void close(Runnable completion) {
        closed = true;
        stopped = () -> { displays.unregisterDisplayListener(this); completion.run(); };
        leases.clear();
        List<Consumer<Exception>> rejected = new ArrayList<>(failures);
        ready.clear();
        failures.clear();
        for (Consumer<Exception> callback : rejected) callback.accept(new IllegalStateException("Android display session has ended"));
        if (dark) { if (!restoring) restore(); }
        else stopped.run();
    }
}
