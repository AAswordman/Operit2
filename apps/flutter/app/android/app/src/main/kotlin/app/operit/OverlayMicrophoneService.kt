package app.operit

import android.Manifest
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import io.flutter.plugin.common.MethodChannel

/** Keeps the microphone permission in use only for the owner's bounded recording. */
class OverlayMicrophoneService : Service() {
    companion object {
        private const val CHANNEL = "overlay_microphone"
        private const val NOTIFICATION = 4320
        private var sequence = 0L
        private var pending: MethodChannel.Result? = null

        /** Opens the permission activity in its own task without foregrounding the chat. */
        fun begin(context: Context, result: MethodChannel.Result) {
            if (pending != null) {
                result.error("MICROPHONE_BUSY", "A microphone request is pending", null)
                return
            }
            pending = result
            val id = ++sequence
            try {
                context.startActivity(Intent(context, OverlayMicrophoneActivity::class.java)
                    .putExtra("request", id)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION))
            } catch (error: Exception) {
                fail(id, error.message)
            }
        }

        /** Rejects late callbacks after cancellation or a new microphone request. */
        fun waiting(id: Long): Boolean = id == sequence && pending != null

        /** Reports a permission or service failure to the initiating recording. */
        fun fail(id: Long, message: String?) {
            if (!waiting(id)) return
            val reply = pending
            pending = null
            reply?.error("MICROPHONE_UNAVAILABLE", message, null)
        }

        /** Invalidates pending permission results and removes the recording notification. */
        fun end(context: Context) {
            fail(sequence, "Recording cancelled")
            context.stopService(Intent(context, OverlayMicrophoneService::class.java))
        }
    }

    /** Starts the recorder only after Android accepts the foreground microphone type. */
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val id = intent?.getLongExtra("request", 0) ?: 0
        if (!waiting(id)) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        try {
            val title = getString(R.string.overlay_microphone)
            if (Build.VERSION.SDK_INT >= 26) {
                checkNotNull(getSystemService(NotificationManager::class.java)).createNotificationChannel(
                    NotificationChannel(CHANNEL, title, NotificationManager.IMPORTANCE_LOW),
                )
            }
            val notification = NotificationCompat.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.ic_btn_speak_now)
                .setContentTitle(title).setOngoing(true).setSilent(true).build()
            if (Build.VERSION.SDK_INT >= 30) {
                startForeground(NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
            } else {
                startForeground(NOTIFICATION, notification)
            }
            val reply = pending
            pending = null
            reply?.success(null)
        } catch (error: Exception) {
            fail(id, error.message)
            stopSelf(startId)
        }
        return START_NOT_STICKY
    }

    /** The recorder is owned by Flutter and never binds to this service. */
    override fun onBind(intent: Intent?): IBinder? = null
}

/** Starts the user-requested microphone service from a resumed activity on Android 14+. */
class OverlayMicrophoneActivity : Activity() {
    private val requestId get() = intent.getLongExtra("request", 0)
    private var asking = false

    /** Requests microphone access on the user's first tap, then starts one capture. */
    override fun onResume() {
        super.onResume()
        if (!OverlayMicrophoneService.waiting(requestId)) return finish()
        if (asking) return
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            asking = true
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
            return
        }
        try {
            ContextCompat.startForegroundService(this,
                Intent(this, OverlayMicrophoneService::class.java).putExtra("request", requestId))
        } catch (error: Exception) {
            OverlayMicrophoneService.fail(requestId, error.message)
        }
        finish()
    }

    /** Leaves the recording stopped when the permission dialog is cancelled. */
    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        asking = false
        if (results.firstOrNull() != PackageManager.PERMISSION_GRANTED) {
            OverlayMicrophoneService.fail(requestId, "Microphone permission was not granted")
            finish()
        }
    }
}
