package app.operit.windowsmoke;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Binder;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.util.Log;
import android.widget.TextView;
import app.operit.windowserver.IUiServer;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;

/** Device-only owner exercising the production payload and shell automation Binder protocols. */
public final class SmokeActivity extends Activity {
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final Binder owner = new Binder();
    private IUiServer server;
    private TextView status;
    private int backgroundClicks;
    private final BroadcastReceiver ready = new BroadcastReceiver() {
        /** Attaches this live test owner to the uninstalled production window server. */
        @Override public void onReceive(Context context, Intent intent) {
            if (!"device-smoke".equals(intent.getStringExtra("nonce"))) return;
            server = IUiServer.Stub.asInterface(intent.getBundleExtra("endpoint").getBinder("server"));
            worker.execute(() -> {
                try {
                    if (server.getProtocolVersion() != 4) throw new IllegalStateException("Wrong server protocol");
                    server.attach(owner, app.operit.AndroidWindowSession.forServer(server.asBinder()));
                    try (java.io.FileOutputStream output = openFileOutput("ready", MODE_PRIVATE)) {
                        output.write("ready".getBytes(StandardCharsets.UTF_8));
                    }
                    report("READY", "uid=" + android.os.Process.myUid());
                } catch (Exception error) { report("ERROR", error.toString()); }
            });
        }
    };
    /** Registers the same shell-permission-protected handoff as the Android Host. */
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        status = new TextView(this);
        status.setText("Operit native window device test\nWaiting for standalone /data/local/tmp payload…");
        status.setTextSize(18);
        status.setPadding(32, 64, 32, 32);
        status.setOnClickListener(view -> recordBackgroundClick());
        setContentView(status);
        registerReceiver(ready, new IntentFilter(getPackageName() + ".UI_SERVER_READY"),
                android.Manifest.permission.DUMP, null, Context.RECEIVER_EXPORTED);
        execute(getIntent());
    }

    /** Receives explicit device-test requests without changing production tool interfaces. */
    @Override public void onNewIntent(Intent intent) { super.onNewIntent(intent); execute(intent); }

    /** Records physical clicks reaching the activity outside a hosted overlay. */
    private void recordBackgroundClick() {
        try (java.io.FileOutputStream output = openFileOutput("background-clicks", MODE_PRIVATE)) {
            output.write(Integer.toString(++backgroundClicks).getBytes(StandardCharsets.UTF_8));
        } catch (java.io.IOException error) {
            throw new IllegalStateException("Cannot record background input", error);
        }
    }

    /** Sends one actual Binder request and records its unmodified result in logcat. */
    private void execute(Intent intent) {
        String request = intent.getStringExtra("request");
        if (request == null) return;
        boolean tree = intent.getBooleanExtra("automation", false);
        String sequence = intent.getStringExtra("sequence");
        worker.execute(() -> {
            try {
                String result;
                if (tree) {
                    ParcelFileDescriptor pipe = server.executeAutomation(request);
                    try (ParcelFileDescriptor.AutoCloseInputStream stream = new ParcelFileDescriptor.AutoCloseInputStream(pipe)) {
                        java.io.ByteArrayOutputStream bytes = new java.io.ByteArrayOutputStream();
                        byte[] chunk = new byte[8192];
                        int count;
                        while ((count = stream.read(chunk)) != -1) bytes.write(chunk, 0, count);
                        result = bytes.toString("UTF-8");
                    }
                } else result = server.execute(request);
                try (java.io.FileOutputStream output = openFileOutput("result-" + sequence + ".json", MODE_PRIVATE)) {
                    output.write(result.getBytes(StandardCharsets.UTF_8));
                }
                Log.i("OperitWindowSmoke", "RESULT " + sequence + " STORED");
            } catch (Exception error) { Log.e("OperitWindowSmoke", "RESULT " + sequence + " ERROR " + error); }
        });
    }

    /** Displays connection state while preserving raw command results in logcat. */
    private void report(String event, String detail) {
        Log.i("OperitWindowSmoke", event + " " + detail);
        runOnUiThread(() -> status.setText("Operit native window device test\n" + event + "\n" + detail));
    }

    /** Releases the test owner's registrations and worker. */
    @Override public void onDestroy() {
        unregisterReceiver(ready);
        worker.shutdown();
        super.onDestroy();
    }
}
