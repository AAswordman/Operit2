package app.operit

import android.app.Service
import app.operit.keep_alive.KeepAliveServiceHost
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import java.util.UUID
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean

class OperitCoreService : Service() {
    companion object {
        private const val TAG = "OperitCoreService"
        private const val notificationChannelId = "operit_core_runtime"
        private const val notificationId = 2401
        private const val actionStart = "app.operit.action.START_CORE_RUNTIME"
        private const val actionSchedule = "app.operit.action.DELIVER_HOST_EVENT_SCHEDULE"
        private const val extraSchedule = "schedule"
        private const val extraWakeToken = "scheduleWakeToken"
        private const val startupTimeoutMillis = 120_000L
        // Both the alarm receiver and service callbacks run on the application main thread.
        private val startupLocks = mutableMapOf<String, PowerManager.WakeLock>()

        private fun releaseStartup(token: String?) {
            val lock = startupLocks.remove(token ?: return) ?: return
            if (lock.isHeld) lock.release()
        }

        private const val extraFiredAtMillis = "firedAtMillis"

        /** Starts the process-level Core foreground service. */
        fun start(context: Context) {
            val applicationContext = context.applicationContext
            val intent = Intent(applicationContext, OperitCoreService::class.java).apply {
                action = actionStart
            }
            startService(applicationContext, intent)
        }

        /** Transfers an alarm to the service before entering the native task scheduler. */
        internal fun deliverSchedule(
            context: Context,
            schedule: AndroidHostEventSchedule,
            firedAtMillis: Long,
        ) {
            val applicationContext = context.applicationContext
            val intent = Intent(applicationContext, OperitCoreService::class.java).apply {
                action = actionSchedule
                putExtra(extraSchedule, schedule.toJson().toString())
                putExtra(extraFiredAtMillis, firedAtMillis)
            }
            val power = checkNotNull(applicationContext.getSystemService(PowerManager::class.java))
            val token = UUID.randomUUID().toString()
            intent.putExtra(extraWakeToken, token)
            val lock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "${applicationContext.packageName}:host-event-handoff")
            lock.setReferenceCounted(false)
            lock.acquire(startupTimeoutMillis)
            startupLocks[token] = lock
            try {
                Handler(applicationContext.mainLooper).postDelayed({ releaseStartup(token) }, startupTimeoutMillis)
                startService(applicationContext, intent)
            } catch (error: Throwable) {
                releaseStartup(token)
                throw error
            }
        }

        /** Starts the Android service using the required foreground-service API. */
        private fun startService(applicationContext: Context, intent: Intent) {
            val started = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                applicationContext.startForegroundService(intent)
            } else {
                applicationContext.startService(intent)
            }
            checkNotNull(started) { "Android could not start Core service" }
        }
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val runtimeStartRequested = AtomicBoolean(false)
    private val destroyed = AtomicBoolean(false)
    private lateinit var runtimeHost: AndroidRuntimeHost

    /** Creates the foreground service and starts the persistent Runtime. */
    override fun onCreate() {
        super.onCreate()
        KeepAliveServiceHost.attach(
            this,
            notificationChannelId,
            notificationId,
            getString(R.string.operit_core_service_name),
            getString(R.string.operit_core_service_status),
            R.drawable.ic_stat_operit,
        )
        runtimeHost = AndroidCoreRuntime.get(applicationContext)
        ensureRuntimeStarted()
    }

    /** Keeps the Core service active across task removal and process recreation. */
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureRuntimeStarted()
        when (intent?.action) {
            actionSchedule -> deliverScheduledEvent(intent)
            KeepAliveServiceHost.STOP_WORK_ACTION -> {
                val workId = requireNotNull(intent.getStringExtra(KeepAliveServiceHost.WORK_ID_EXTRA))
                runtimeHost.stopBackgroundWork(workId)
            }
            KeepAliveServiceHost.DISMISS_WORK_ACTION -> {
                val workId = requireNotNull(intent.getStringExtra(KeepAliveServiceHost.WORK_ID_EXTRA))
                KeepAliveServiceHost.dismissWork(workId)
            }
        }
        return START_STICKY
    }

    /** Dispatches the consumed alarm only after onCreate established foreground protection. */
    private fun deliverScheduledEvent(intent: Intent) {
        try {
            submitScheduledEvent(intent)
        } finally {
            releaseStartup(intent.getStringExtra(extraWakeToken))
        }
    }

    private fun submitScheduledEvent(intent: Intent) {
        val schedule = AndroidHostEventSchedule.fromStored(
            JSONObject(requireNotNull(intent.getStringExtra(extraSchedule))),
        )
        check(intent.hasExtra(extraFiredAtMillis)) { "Scheduled event firing time is required" }
        val firedAtMillis = intent.getLongExtra(extraFiredAtMillis, 0L)
        deliverScheduledEvent(schedule, firedAtMillis)
    }

    private fun deliverScheduledEvent(schedule: AndroidHostEventSchedule, firedAtMillis: Long) {
        val retain: (UndeliveredHostEventFire) -> Unit = {
            AndroidHostEventScheduler.retainUndelivered(applicationContext, it)
        }
        val submission = HostEventHandoff.submitDelivery(
            schedule = schedule,
            firedAtMillis = firedAtMillis,
            submitBackground = { fired, atMillis ->
                KeepAliveServiceHost.beginHostEventSchedule()
                try {
                    runtimeHost.runBackground {
                        try {
                            val outcome = HostEventHandoff.completeDelivery(
                                schedule = fired,
                                firedAtMillis = atMillis,
                                emit = {
                                    val response = JSONObject(OperitRuntimeNative.emitHostRuntimeEventSchedule(
                                        runtimeHost.ensureRuntimeHandle(),
                                        fired.scheduleId,
                                        fired.nextFireAtMillis,
                                        atMillis,
                                    ))
                                    check(response.getBoolean("ok")) {
                                        response.optString("error", "Core rejected Android host event schedule")
                                    }
                                },
                                retain = retain,
                            )
                            AndroidHostEventScheduler.recordHandoffOutcome(applicationContext, fired.scheduleId, outcome)
                        } finally {
                            mainHandler.post { KeepAliveServiceHost.endHostEventSchedule() }
                        }
                    }
                } catch (error: Throwable) {
                    KeepAliveServiceHost.endHostEventSchedule()
                    throw error
                }
            },
            retain = retain,
        )
        AndroidHostEventScheduler.recordHandoffOutcome(applicationContext, schedule.scheduleId, submission)
    }

    /** Exposes no binder because Flutter communicates through its platform channel. */
    override fun onBind(intent: Intent?): IBinder? = null

    /** Releases Android event receivers owned by the foreground service. */
    override fun onDestroy() {
        destroyed.set(true)
        AndroidHostEventScheduler.stopLocalTimer()
        HostEventBridge.clear(applicationContext)
        KeepAliveServiceHost.detach(this)
        super.onDestroy()
    }

    /** Starts Runtime initialization once and installs system event receivers. */
    private fun ensureRuntimeStarted() {
        if (!runtimeHost.isStorageConfigured()) {
            Log.i(TAG, "Core Runtime startup waiting for Flutter storage roots")
            return
        }
        if (!runtimeStartRequested.compareAndSet(false, true)) {
            return
        }
        runtimeHost.runBackground {
            try {
                runtimeHost.ensureRuntimeHandle()
                mainHandler.post {
                    if (!destroyed.get()) {
                        AndroidHostEventScheduler.startLocalTimer(applicationContext, deliver = ::deliverScheduledEvent)
                        HostEventBridge.startHostEventReceivers(
                            applicationContext,
                            runtimeHost::emitRuntimeEvent,
                        )
                    }
                }
            } catch (error: Throwable) {
                Log.e(TAG, "Core Runtime startup failed", error)
                mainHandler.post { stopSelf() }
                NativeCrashActivity.start(
                    applicationContext,
                    "Core Runtime startup failed\n\n${error.stackTraceToString()}",
                )
            }
        }
    }

}
