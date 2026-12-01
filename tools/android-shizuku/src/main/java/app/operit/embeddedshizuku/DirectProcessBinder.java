package app.operit.embeddedshizuku;

import android.content.IContentProvider;
import android.os.Bundle;
import android.os.IBinder;
import rikka.hidden.compat.ActivityManagerApis;
import rikka.shizuku.server.api.IContentProviderUtils;

/** Hands a directly launched process to its owning app without using the Shizuku manager. */
public final class DirectProcessBinder {
    /** Publishes an endpoint through the owning user's provider and obtains its death token. */
    public static IBinder publish(String packageName, int ownerUid, String nonce, IBinder endpoint)
            throws Exception {
        String authority = packageName + ".shizuku";
        IContentProvider provider = ActivityManagerApis.getContentProviderExternal(
                authority, ownerUid / 100000, null, authority);
        if (provider == null) throw new IllegalStateException("Terminal owner provider is unavailable: " + authority);
        try {
            Bundle extras = new Bundle();
            extras.putString("nonce", nonce);
            extras.putBinder("terminal", endpoint);
            Bundle result = IContentProviderUtils.callCompat(
                    provider, null, authority, "sendTerminalBinder", null, extras);
            IBinder owner = result == null ? null : result.getBinder("owner");
            if (owner == null) throw new IllegalStateException("Terminal owner rejected the process handoff");
            return owner;
        } finally {
            ActivityManagerApis.removeContentProviderExternal(authority, null);
        }
    }
}
