package app.operit.uiserver;

import android.content.ContentResolver;
import android.content.Context;
import android.content.IContentProvider;
import android.os.Binder;
import android.os.IBinder;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.LinkedHashMap;
import java.util.Map;

/** Acquires providers as an external shell process without a registered application thread. */
final class ShellContentResolver extends ContentResolver implements AutoCloseable {
    private final Object manager;
    private final Method acquire;
    private final Method release;
    private final int userId;
    private final Map<String, Entry> providers = new LinkedHashMap<>();

    /** Keeps one external provider token alive until all resolver clients release it. */
    private static final class Entry {
        final IBinder token = new Binder();
        IContentProvider provider;
        int references;
    }

    /** Resolves the same external-provider APIs used by Android shell commands. */
    ShellContentResolver(Context context, int userId) throws ReflectiveOperationException {
        super(context);
        this.userId = userId;
        manager = Class.forName("android.app.ActivityManager").getMethod("getService").invoke(null);
        Class<?> service = Class.forName("android.app.IActivityManager");
        acquire = service.getMethod("getContentProviderExternal", String.class, int.class, IBinder.class, String.class);
        release = service.getMethod("removeContentProviderExternalAsUser", String.class, IBinder.class, int.class);
    }

    /** Acquires a stable reference using shell's external-provider identity. */
    protected synchronized IContentProvider acquireProvider(Context context, String authority) {
        Entry entry = providers.get(authority);
        if (entry == null) {
            entry = new Entry();
            Object holder = invoke(acquire, authority, userId, entry.token, "com.android.shell");
            if (holder == null) return null;
            try {
                entry.provider = (IContentProvider) holder.getClass().getField("provider").get(holder);
            } catch (ReflectiveOperationException error) {
                invoke(release, authority, entry.token, userId);
                throw new IllegalStateException("Cannot read shell provider endpoint", error);
            }
            if (entry.provider == null) {
                invoke(release, authority, entry.token, userId);
                return null;
            }
            providers.put(authority, entry);
        }
        entry.references++;
        return entry.provider;
    }

    /** Returns only providers already held by this shell resolver. */
    protected synchronized IContentProvider acquireExistingProvider(Context context, String authority) {
        Entry entry = providers.get(authority);
        if (entry == null) return null;
        entry.references++;
        return entry.provider;
    }

    /** Uses the same external lifetime for unstable references. */
    protected IContentProvider acquireUnstableProvider(Context context, String authority) {
        return acquireProvider(context, authority);
    }

    /** Drops the external token when its final local client releases the provider. */
    public synchronized boolean releaseProvider(IContentProvider provider) {
        for (var iterator = providers.entrySet().iterator(); iterator.hasNext();) {
            var held = iterator.next();
            Entry entry = held.getValue();
            if (!entry.provider.asBinder().equals(provider.asBinder())) continue;
            if (--entry.references == 0) {
                invoke(release, held.getKey(), entry.token, userId);
                iterator.remove();
            }
            return true;
        }
        return false;
    }

    /** Balances an unstable acquisition through the same external token. */
    public boolean releaseUnstableProvider(IContentProvider provider) { return releaseProvider(provider); }

    /** Removes every local reference when Android reports the exact provider's death. */
    public synchronized void unstableProviderDied(IContentProvider provider) {
        for (var iterator = providers.entrySet().iterator(); iterator.hasNext();) {
            var held = iterator.next();
            if (!held.getValue().provider.asBinder().equals(provider.asBinder())) continue;
            invoke(release, held.getKey(), held.getValue().token, userId);
            iterator.remove();
        }
    }

    /** Propagates framework failures without trying the application-provider path. */
    private Object invoke(Method method, Object... arguments) {
        try { return method.invoke(manager, arguments); }
        catch (InvocationTargetException error) {
            Throwable cause = error.getCause();
            if (cause instanceof RuntimeException runtime) throw runtime;
            throw new IllegalStateException("Shell provider operation failed", cause);
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException("Cannot call shell provider service", error);
        }
    }

    /** Releases all remaining external provider tokens before the shell process exits. */
    @Override public synchronized void close() {
        for (var held : providers.entrySet()) invoke(release, held.getKey(), held.getValue().token, userId);
        providers.clear();
    }
}
