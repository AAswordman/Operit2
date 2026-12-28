package app.operit.keep_alive;

import android.app.Activity;
import android.app.Service;
import android.content.ComponentName;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;
import org.robolectric.util.ReflectionHelpers;
import static org.junit.Assert.*;
import static org.robolectric.Shadows.shadowOf;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 28, manifest = Config.NONE)
public class CoreCpuHostTest {
    public static class TestService extends Service {
        @Override public IBinder onBind(Intent intent) { return null; }
    }

    private PowerManager.WakeLock lock() {
        return ReflectionHelpers.getStaticField(KeepAliveServiceHost.class, "cpuLock");
    }

    @Test public void foregroundSurvivesIdleAndProtectsDeliveryUntilLastCompletion() {
        Service owner = Robolectric.buildService(TestService.class).create().get();
        ComponentName launcher = new ComponentName(owner, Activity.class);
        IntentFilter filter = new IntentFilter(Intent.ACTION_MAIN);
        filter.addCategory(Intent.CATEGORY_LAUNCHER);
        var packages = shadowOf(owner.getPackageManager());
        packages.addActivityIfNotPresent(launcher);
        packages.addIntentFilterForActivity(launcher, filter);
        assertNotNull(owner.getPackageManager().getLaunchIntentForPackage(owner.getPackageName()));
        PowerManager power = owner.getSystemService(PowerManager.class);
        shadowOf(power).setIsInteractive(false);
        KeepAliveServiceHost.attach(owner, "core", 2401, "Core", "Running", android.R.drawable.ic_dialog_info);
        try {
            PowerManager.WakeLock initial = lock();
            assertTrue(initial.isHeld());
            KeepAliveServiceHost.publishWorkSnapshot("{\"schemaVersion\":1,\"revision\":1,\"works\":[]}");
            assertFalse(initial.isHeld());
            assertEquals("continuous", KeepAliveServiceHost.report().get("protection"));
            KeepAliveServiceHost.beginHostEventSchedule();
            KeepAliveServiceHost.beginHostEventSchedule();
            PowerManager.WakeLock delivery = lock();
            KeepAliveServiceHost.endHostEventSchedule();
            assertTrue(delivery.isHeld());
            KeepAliveServiceHost.endHostEventSchedule();
            assertFalse(delivery.isHeld());
            assertThrows(IllegalArgumentException.class, () -> KeepAliveServiceHost.publishWorkSnapshot("{}"));
            assertTrue(lock().isHeld());
            KeepAliveServiceHost.publishWorkSnapshot("{\"schemaVersion\":1,\"revision\":2,\"works\":[]}");
            assertNull(lock());
            shadowOf(power).setIsInteractive(true);
            owner.sendBroadcast(new Intent(Intent.ACTION_SCREEN_ON));
            shadowOf(Looper.getMainLooper()).idle();
            assertTrue(lock().isHeld());
        } finally {
            KeepAliveServiceHost.detach(owner);
        }
        assertNull(lock());
        assertEquals("unavailable", KeepAliveServiceHost.report().get("protection"));
    }
}
