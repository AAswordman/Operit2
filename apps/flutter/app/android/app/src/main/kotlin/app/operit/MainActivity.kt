package app.operit

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.Display
import app.operit.keep_alive.OperitKeepAlivePlugin
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import dev.floating_windows.FloatingWindowsPlugin

class MainActivity : FlutterActivity() {
    /** Selects the runtime fixed by this APK's build configuration. */
    val isExternalRuntime: Boolean get() = BuildConfig.OPERIT_EXTERNAL_RUNTIME
    companion object {
        private const val TAG = "OperitMainActivity"
        private const val REFRESH_MODE_RETRY_INTERVAL_MS = 15_000L
        private const val REFRESH_RATE_DROP_THRESHOLD_HZ = 20f
        const val NOTIFICATION_ACTIVATION_EXTRA = "app.operit.notificationActivation"
        @Volatile private var activeActivity: MainActivity? = null

        fun currentActivity(): MainActivity? = activeActivity
    }

    private lateinit var runtimeHost: AndroidRuntimeHost
    private lateinit var ownerSystem: OwnerSystemCapabilityChannel
    private lateinit var runtimeRouter: RuntimeMethodChannelRouter
    private lateinit var nativeCrashChannel: NativeCrashChannel
    private lateinit var incomingFileChannel: IncomingFileChannel
    internal val documentPickerRequest = DocumentPickerRequest()
    private var pendingNotificationActivation: Map<String, String>? = null
    private var notificationActivationReceiverReady = false
    @Volatile private var appliedRefreshModeId: Int = 0
    @Volatile private var lastAppliedModeListMaxHz: Float = 0f
    @Volatile private var lastRefreshModeWriteAtMs: Long = 0L
    private var visibleBeforeLaunch = false
    private var returnAfterAssist = false

    /** Restores the other task only after the requested system overlay has opened. */
    fun assistantOverlayShown() {
        if (!returnAfterAssist) return
        returnAfterAssist = false
        moveTaskToBack(true)
    }

    /** Cancels a pending return when the user leaves before the overlay is ready. */
    override fun onStop() {
        visibleBeforeLaunch = false
        returnAfterAssist = false
        super.onStop()
    }

    /** Initializes the runtime host while Flutter owns the system bar layout. */
    override fun onCreate(savedInstanceState: Bundle?) {
        // Flutter attaches the work notification listener during super.onCreate.
        clearRestoredActivation(intent, savedInstanceState != null)
        super.onCreate(savedInstanceState)
        activeActivity = this
        recordLaunchActivation(intent)
        incomingFileChannel.receive(intent)
        requestHighestRefreshRate(fromResume = false)
    }

    /** Refreshes host activity state without overriding Flutter system bars. */
    override fun onResume() {
        super.onResume()
        visibleBeforeLaunch = true
        activeActivity = this
        requestHighestRefreshRate(fromResume = true)
    }

    override fun onDestroy() {
        if (activeActivity === this) {
            OverlayMicrophoneService.end(this)
            activeActivity = null
        }
        super.onDestroy()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val runtimeHost = ensureRuntimeHost()
        val ownerSystem = ensureOwnerSystem(runtimeHost)
        FloatingWindowsPlugin.setEngineConfigurer { childEngine ->
            val childRouter = RuntimeMethodChannelRouter(this, runtimeHost, ownerSystem)
            childRouter.configure(childEngine.dartExecutor.binaryMessenger)
            childEngine.addEngineLifecycleListener(object : FlutterEngine.EngineLifecycleListener {
                override fun onPreEngineRestart() {}
                override fun onEngineWillDestroy() { childRouter.clear() }
            })
        }

        runtimeRouter = RuntimeMethodChannelRouter(this, runtimeHost, ownerSystem)
        runtimeRouter.configure(flutterEngine.dartExecutor.binaryMessenger)
        nativeCrashChannel = NativeCrashChannel(this)
        nativeCrashChannel.configure(flutterEngine.dartExecutor.binaryMessenger)
        incomingFileChannel = IncomingFileChannel(this, flutterEngine.dartExecutor.binaryMessenger)
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        if (::incomingFileChannel.isInitialized) incomingFileChannel.clear()
        try {
            if (::ownerSystem.isInitialized) {
                ownerSystem.release()
            }
            if (::runtimeRouter.isInitialized) {
                runtimeRouter.clear()
            }
        } catch (_: Exception) {
        }
        super.cleanUpFlutterEngine(flutterEngine)
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        if (::runtimeRouter.isInitialized &&
            runtimeRouter.onRequestPermissionsResult(requestCode, permissions, grantResults)
        ) {
            return
        }
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    /** Delivers document-picker results to platform channels that own the selected content stream. */
    @Deprecated("Deprecated in Android API 35")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (documentPickerRequest.onActivityResult(requestCode, resultCode, data)) return
        if (::runtimeRouter.isInitialized && runtimeRouter.onActivityResult(requestCode, resultCode)) {
            return
        }
        super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onNewIntent(intent: Intent) {
        clearRestoredActivation(intent, false)
        super.onNewIntent(intent)
        setIntent(intent)
        recordLaunchActivation(intent)
        incomingFileChannel.receive(intent)
    }

    /** Rejects accidental local runtime creation from a module client process. */
    fun ensureHostEventRuntimeHandle(): Long {
        check(!isExternalRuntime) { "The module client does not own a local Core" }
        return ensureRuntimeHost().ensureRuntimeHandle()
    }

    fun handleRuntimeHostRequest(methodName: String, payloadJson: String): String {
        return ensureOwnerSystem(ensureRuntimeHost()).handleRuntimeHostRequest(methodName, payloadJson)
    }

    /** Returns and clears the notification activation recorded during application startup. */
    fun takeNotificationActivation(): Map<String, String>? {
        val activation = pendingNotificationActivation
        pendingNotificationActivation = null
        return activation
    }

    /** Marks the Dart notification receiver ready and dispatches the queued activation. */
    fun markNotificationActivationReceiverReady() {
        notificationActivationReceiverReady = true
        val activation = takeNotificationActivation() ?: return
        runtimeRouter.emitNotificationActivation(activation)
    }

    /** Returns the process-level Runtime host shared with the Core service. */
    private fun ensureRuntimeHost(): AndroidRuntimeHost {
        if (!::runtimeHost.isInitialized) {
            runtimeHost = AndroidCoreRuntime.get(applicationContext)
        }
        return runtimeHost
    }

    private fun ensureOwnerSystem(runtimeHost: AndroidRuntimeHost): OwnerSystemCapabilityChannel {
        if (!::ownerSystem.isInitialized) {
            ownerSystem = OwnerSystemCapabilityChannel(this, runtimeHost)
        }
        return ownerSystem
    }

    /** Prevents task restoration from replaying a notification tap or assistant gesture. */
    private fun clearRestoredActivation(intent: Intent?, restoring: Boolean) {
        if (intent == null) return
        if (!restoring && (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) return
        if (intent.action == Intent.ACTION_ASSIST) intent.action = null
        intent.removeExtra(NOTIFICATION_ACTIVATION_EXTRA)
        OperitKeepAlivePlugin.clearWorkActivation(intent)
    }

    /** Routes assistant gestures without forwarding assist context or changing the selected chat. */
    private fun recordLaunchActivation(intent: Intent) {
        returnAfterAssist = intent.action == Intent.ACTION_ASSIST && !visibleBeforeLaunch
        if (intent.action == Intent.ACTION_ASSIST) {
            intent.action = null
            deliverLaunchActivation(mapOf("type" to "system_assistant"))
            return
        }
        val encodedActivation = intent.getStringExtra(NOTIFICATION_ACTIVATION_EXTRA) ?: return
        intent.removeExtra(NOTIFICATION_ACTIVATION_EXTRA)
        val decoded = NotificationActivationCodec.decode(encodedActivation) { message, error ->
            Log.w(TAG, message, error)
        }
        if (decoded is NotificationActivationDecode.Accepted) {
            deliverLaunchActivation(decoded.activation)
        }
    }

    /** Reuses the main engine's activation queue until Flutter has installed its receiver. */
    private fun deliverLaunchActivation(activation: Map<String, String>) {
        if (notificationActivationReceiverReady && ::runtimeRouter.isInitialized) {
            runtimeRouter.emitNotificationActivation(activation)
        } else {
            pendingNotificationActivation = activation
        }
    }

    private fun requestHighestRefreshRate(fromResume: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return
        }
        val display = currentDisplay() ?: return
        val currentMode = display.mode ?: return
        val preferredMode =
            display.supportedModes
                .filter {
                    it.physicalWidth == currentMode.physicalWidth &&
                        it.physicalHeight == currentMode.physicalHeight
                }
                .maxByOrNull { it.refreshRate }
                ?: return

        if (preferredMode.modeId == currentMode.modeId) {
            appliedRefreshModeId = preferredMode.modeId
            return
        }

        val nowMs = android.os.SystemClock.elapsedRealtime()
        val appliedModeUnchanged = appliedRefreshModeId != 0 &&
            lastAppliedModeListMaxHz > 0f &&
            lastAppliedModeListMaxHz == preferredMode.refreshRate &&
            preferredMode.modeId == appliedRefreshModeId
        val throttled = lastRefreshModeWriteAtMs != 0L &&
            nowMs - lastRefreshModeWriteAtMs < REFRESH_MODE_RETRY_INTERVAL_MS
        val mildlyDowngraded = appliedRefreshModeId != 0 &&
            (preferredMode.refreshRate - currentMode.refreshRate) < REFRESH_RATE_DROP_THRESHOLD_HZ
        if (fromResume && (appliedModeUnchanged || mildlyDowngraded || throttled)) {
            return
        }

        val attributes = window.attributes
        if (attributes.preferredDisplayModeId == preferredMode.modeId) {
            appliedRefreshModeId = preferredMode.modeId
            lastAppliedModeListMaxHz = preferredMode.refreshRate
            return
        }
        lastRefreshModeWriteAtMs = nowMs
        appliedRefreshModeId = preferredMode.modeId
        lastAppliedModeListMaxHz = preferredMode.refreshRate
        attributes.preferredDisplayModeId = preferredMode.modeId
        window.attributes = attributes
        Log.i(
            TAG,
            "Requested display mode ${preferredMode.physicalWidth}x${preferredMode.physicalHeight}@${preferredMode.refreshRate}Hz",
        )
    }

    @Suppress("DEPRECATION")
    private fun currentDisplay(): Display? {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            display
        } else {
            windowManager.defaultDisplay
        }
    }

}
