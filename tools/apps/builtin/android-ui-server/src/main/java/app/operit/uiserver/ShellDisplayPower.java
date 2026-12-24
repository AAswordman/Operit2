package app.operit.uiserver;

import android.app.KeyguardManager;
import android.content.Context;
import android.hardware.display.DisplayManager;
import android.os.Handler;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;
import android.view.Display;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.function.Consumer;

/** Keeps Android interactive for live shell UI sessions. */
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
    private long deadline;
    private boolean waking, dismissed, closed;
    private Exception failure;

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
        if (ready.isEmpty() && !waking) deadline = SystemClock.uptimeMillis() + 5000;
        ready.add(operation);
        failures.add(rejected);
        advance();
    }

    /** Releases one owner while preserving other video, manual-control and automation sessions. */
    void release(String lease) {
        leases.remove(lease);
        if (leases.isEmpty()) {
            releaseWakeLock();
            failure = null;
        }
    }

    /** Stops wake polling and releases the display lock after its last owner leaves. */
    private void releaseWakeLock() {
        main.removeCallbacks(poll);
        waking = false;
        if (awake != null) {
            awake.release();
            awake = null;
        }
    }

    /** Wakes the primary display through Android's normal power management. */
    private void wake() throws Exception {
        waking = true;
        dismissed = false;
        deadline = SystemClock.uptimeMillis() + 5000;
        if (awake == null) {
            awake = power.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK | PowerManager.ACQUIRE_CAUSES_WAKEUP,
                    "Operit:ui-server");
            awake.acquire();
        } else {
            PowerManager.class.getMethod("wakeUp", long.class, int.class, String.class)
                    .invoke(power, SystemClock.uptimeMillis(), 2, "Operit:ui-server");
        }
    }

    /** Advances wake and keyguard transitions through scheduled callbacks. */
    private void advance() {
        main.removeCallbacks(poll);
        try {
            Display primary = displays.getDisplay(Display.DEFAULT_DISPLAY);
            if (primary == null) throw new IllegalStateException("Android primary display has closed");
            if (closed || leases.isEmpty() || failure != null) return;
            if (!power.isInteractive() || primary.getState() == Display.STATE_OFF
                    || primary.getState() == Display.STATE_DOZE || primary.getState() == Display.STATE_DOZE_SUSPEND) {
                if (!waking) wake();
                schedule();
                return;
            }
            if (primary.getState() != Display.STATE_ON) { schedule(); return; }
            waking = false;
            KeyguardManager keyguard = context.getSystemService(KeyguardManager.class);
            if (awake != null && keyguard.isKeyguardLocked() && !keyguard.isKeyguardSecure()) {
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
        Log.e("OperitUiServer", "Display wake failed", error);
        List<Consumer<Exception>> rejected = new ArrayList<>(failures);
        ready.clear();
        failures.clear();
        for (Consumer<Exception> callback : rejected) callback.accept(error);
        releaseWakeLock();
    }

    /** Rechecks pending work without waking an idle session after the user turns the screen off. */
    @Override public void onDisplayChanged(int id) {
        if (id == Display.DEFAULT_DISPLAY && failure == null && !ready.isEmpty()) advance();
    }

    /** Leaves unrelated secondary display discovery to the automation endpoint. */
    @Override public void onDisplayAdded(int id) { }

    /** Lets the next readiness check report loss of the exact primary display. */
    @Override public void onDisplayRemoved(int id) { onDisplayChanged(id); }

    /** Releases the wake lock before the shell process quits its main Looper. */
    void close(Runnable completion) {
        closed = true;
        displays.unregisterDisplayListener(this);
        releaseWakeLock();
        leases.clear();
        List<Consumer<Exception>> rejected = new ArrayList<>(failures);
        ready.clear();
        failures.clear();
        for (Consumer<Exception> callback : rejected) callback.accept(new IllegalStateException("Android display session has ended"));
        completion.run();
    }
}
