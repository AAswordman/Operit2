package app.operit;

import android.os.Binder;
import android.os.Build;
import android.os.IBinder;
import android.os.IInterface;
import android.os.Parcel;
import android.os.RemoteException;

/** Keeps Android 11 window calls attributed to the application that owns the overlay grant. */
public final class AndroidWindowSession extends Binder {
    private final IBinder session;
    private final IBinder server;

    /** Binds the private window endpoint to the lifetime of the attached shell server. */
    private AndroidWindowSession(IBinder session, IBinder server) {
        this.session = session;
        this.server = server;
    }

    /** Android 11 checks the calling UID for SYSTEM_ALERT_WINDOW even with a registered session. */
    public static IBinder forServer(IBinder server) throws ReflectiveOperationException {
        IInterface owner = (IInterface) Class.forName("android.view.WindowManagerGlobal")
                .getMethod("getWindowSession").invoke(null);
        IBinder session = owner.asBinder();
        return Build.VERSION.SDK_INT == Build.VERSION_CODES.R ? new AndroidWindowSession(session, server) : session;
    }

    /** Sends only private window-session transactions to the owner's existing system connection. */
    @Override protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (Binder.getCallingUid() != 2000 || !server.isBinderAlive())
            throw new SecurityException("Window session requires a live UI server");
        if (code < FIRST_CALL_TRANSACTION || code > LAST_CALL_TRANSACTION)
            return super.onTransact(code, data, reply, flags);
        return session.transact(code, data, reply, flags);
    }
}
