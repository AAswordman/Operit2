package app.operit.windowserver;
import android.view.Surface;
import android.os.ParcelFileDescriptor;

interface IUiServer {
    int getProtocolVersion();
    void attach(IBinder owner, IBinder windowSession);
    String execute(String requestJson);
    void attachVideoSurface(String windowId, in Surface surface);
    void detachVideoSurface(String windowId);
    ParcelFileDescriptor executeAutomation(String requestJson);
}
