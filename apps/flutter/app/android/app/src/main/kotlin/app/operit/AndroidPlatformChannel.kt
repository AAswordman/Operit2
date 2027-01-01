package app.operit

import app.operit.shizuku.EmbeddedShizukuActivity

import android.Manifest
import android.app.AlertDialog
import android.app.AppOpsManager
import android.content.ActivityNotFoundException
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.os.Process
import android.provider.OpenableColumns
import android.provider.Settings
import app.operit.core.tools.system.AndroidRootExecutionMode
import app.operit.core.tools.system.AndroidRootExecutionSettings
import app.operit.core.tools.system.AndroidRootShell
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.Locale
import java.util.UUID

class AndroidPlatformChannel(
    private val activity: MainActivity,
    private val runtimeHost: AndroidRuntimeHost,
) {
    private val storageAccess = AndroidStorageAccess(activity)
    private val localDirectories = AndroidLocalDirectoryAccess(activity, storageAccess::isGranted)
    private val assistantRole = AndroidAssistantRole(activity)
    private val accessibilitySetup = AndroidAccessibilitySetup(activity)
    private val rootSetup = AndroidRootSetup(activity)
    private var pendingPermissionResult: MethodChannel.Result? = null

    fun handle(call: MethodCall, result: MethodChannel.Result): Boolean {
        when (call.method) {
            "localDirectoryRoots" -> localDirectoryRoots(result)
            "localDirectoryList", "localDirectoryCreate" -> localDirectoryOperation(call, result)
            "androidRuntimePaths" -> androidRuntimePaths(result)
            "hostEventScheduleFailures" -> runtimeHost.runRuntime(result) {
                AndroidHostEventScheduler.readUndelivered(activity).map { it.toMap() }
            }
            "localRuntimeStorageDefaults" -> localRuntimeStorageDefaults(result)
            "dataRescue" -> {
                val request = call.arguments as? String
                if (request == null) {
                    result.error("INVALID_ARGS", "dataRescue expects JSON text", null)
                } else {
                    try {
                        val command = org.json.JSONObject(request)
                        when (command.getString("operation")) {
                            "launchMode" -> result.success("{\"ok\":true,\"value\":{\"rescue\":false,\"canManageFiles\":true}}")
                            "runtimeLease" -> acquireRuntimeLease(request, result)
                            "manageFiles" -> {
                                OperitDocumentManagement.open(activity)
                                result.success("{\"ok\":true,\"value\":null}")
                            }
                            else -> runtimeHost.runBackground {
                                try {
                                    val response = OperitRuntimeNative.dataRescue(runtimeHost.defaultRuntimeRootPath(), request, runtimeHost)
                                    activity.runOnUiThread { result.success(response) }
                                } catch (error: Throwable) {
                                    activity.runOnUiThread { result.error("DATA_RESCUE_ERROR", error.message, null) }
                                }
                            }
                        }
                    } catch (error: Throwable) {
                        result.error("DATA_RESCUE_ERROR", error.message, null)
                    }
                }
            }
            "runtimeBootstrapRead" -> runtimeBootstrapRead(result)
            "runtimeBootstrapWrite" -> runtimeBootstrapWrite(call, result)
            "localRuntimeStoragePaths" -> localRuntimeStoragePaths(call, result)
            "setLocalRuntimeStorage" -> setLocalRuntimeStorage(call, result)
            "startLocalCoreService" -> startLocalCoreService(result)
            "switchRuntimeIdentity" -> runtimeHost.runRuntimeAsync(result) {
                runtimeHost.switchRuntimeIdentity(call.argument("runtimeRoot"), call.argument("workspaceRoot"))
            }
            "restartApplication",
            "terminateApplication" -> terminateApplication(result)
            "localRuntimeStartupStatus" -> localRuntimeStartupStatus(result)
            "readClipboardFiles" -> readClipboardFiles(result)
            "readClipboardImages" -> readClipboardImages(result)
            "hostOnboardingPermissionSnapshot" -> hostOnboardingPermissionSnapshot(call, result)
            "hostOnboardingRequestPermission" -> hostOnboardingRequestPermission(call, result)
            else -> return false
        }
        return true
    }

    /** Acquires the native lease, coordinating an idle rescue release when it owns the lock. */
    private fun acquireRuntimeLease(request: String, result: MethodChannel.Result, requestRelease: Boolean = true) {
        runtimeHost.runBackground {
            try {
                val response = OperitRuntimeNative.dataRescue(runtimeHost.defaultRuntimeRootPath(), request, runtimeHost)
                val outcome = org.json.JSONObject(response)
                val blocked = DataRescueHandoff.runtimeBlockedByRescue(outcome)
                activity.runOnUiThread {
                    if (activity.isFinishing || activity.isDestroyed) return@runOnUiThread
                    when {
                        !blocked -> {
                            if (outcome.getBoolean("ok") && outcome.isNull("value")) {
                                DataRescueHandoff.listenForRescue(activity.applicationContext, runtimeHost)
                            }
                            result.success(response)
                        }
                        requestRelease -> DataRescueHandoff.requestRelease(activity.applicationContext) { released ->
                            if (activity.isFinishing || activity.isDestroyed) return@requestRelease
                            if (released) acquireRuntimeLease(request, result, requestRelease = false)
                            else showRescueBusy(request, result)
                        }
                        else -> showRescueBusy(request, result)
                    }
                }
            } catch (error: Throwable) {
                activity.runOnUiThread { result.error("DATA_RESCUE_ERROR", error.message, null) }
            }
        }
    }

    /** Keeps bootstrap suspended while the user waits for rescue work or closes the launch. */
    private fun showRescueBusy(request: String, result: MethodChannel.Result) {
        AlertDialog.Builder(activity)
            .setTitle(R.string.data_rescue_shortcut_short)
            .setMessage(R.string.data_rescue_handoff_busy)
            .setPositiveButton(R.string.data_rescue_handoff_retry) { _, _ -> acquireRuntimeLease(request, result) }
            .setNegativeButton(android.R.string.cancel) { _, _ -> activity.finishAndRemoveTask() }
            .setOnCancelListener { activity.finishAndRemoveTask() }
            .show()
    }

    /** Obtains shared-storage authorization before opening the in-application folder browser. */
    private fun localDirectoryRoots(result: MethodChannel.Result) {
        try {
            storageAccess.request { granted ->
                if (granted) {
                    runtimeHost.runRuntime(result) { localDirectories.roots() }
                } else {
                    result.error("STORAGE_PERMISSION_REQUIRED", "Shared storage permission was not granted", null)
                }
            }
        } catch (error: Exception) {
            result.error("DIRECTORY_ACCESS_ERROR", error.message, null)
        }
    }

    /** Runs local folder enumeration and creation on a Host worker rather than Flutter's UI thread. */
    private fun localDirectoryOperation(call: MethodCall, result: MethodChannel.Result) {
        runtimeHost.runRuntime(result) {
            val path = requireNotNull(call.argument<String>("path")) { "Directory path is required" }
            when (call.method) {
                "localDirectoryList" -> localDirectories.list(path)
                "localDirectoryCreate" -> localDirectories.create(path,
                    requireNotNull(call.argument<String>("name")) { "Folder name is required" })
                else -> error("Unknown local directory operation")
            }
        }
    }

    /** Copies non-image clipboard URIs into cache files and returns their paths. */
    private fun readClipboardFiles(result: MethodChannel.Result) {
        try {
            val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            val clip = clipboard.primaryClip
            val files = mutableListOf<String>()
            if (clip != null) {
                for (index in 0 until clip.itemCount) {
                    val uri = clip.getItemAt(index).uri ?: continue
                    val mimeType = activity.contentResolver.getType(uri)?.trim()?.lowercase(Locale.US)
                    if (mimeType != null && mimeType.startsWith("image/")) {
                        continue
                    }
                    files.add(copyClipboardFile(uri, index))
                }
            }
            result.success(files)
        } catch (error: Throwable) {
            result.error("CLIPBOARD_FILE_READ_ERROR", error.message, null)
        }
    }

    /** Copies one clipboard URI into a private cache file preserving its display name. */
    private fun copyClipboardFile(uri: Uri, index: Int): String {
        if (uri.scheme == "file") {
            return requireNotNull(uri.path) { "Clipboard file URI has no path" }
        }
        val directory = File(activity.cacheDir, "clipboard-files/${UUID.randomUUID()}")
        check(directory.mkdirs()) { "Unable to create clipboard file directory" }
        val file = File(directory, clipboardDisplayName(uri, index))
        val stream = activity.contentResolver.openInputStream(uri)
            ?: throw IllegalStateException("Unable to open clipboard file: $uri")
        stream.use { input -> file.outputStream().use { input.copyTo(it) } }
        return file.absolutePath
    }

    /** Resolves the display name of one clipboard URI. */
    private fun clipboardDisplayName(uri: Uri, index: Int): String {
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (column >= 0 && !cursor.isNull(column)) {
                    val name = File(cursor.getString(column)).name
                    if (name.isNotEmpty()) {
                        return name
                    }
                }
            }
        }
        return "clipboard_$index"
    }

    /** Reads image byte payloads from the Android clipboard. */
    private fun readClipboardImages(result: MethodChannel.Result) {
        try {
            val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            val clip = clipboard.primaryClip
            val images = mutableListOf<Map<String, Any>>()
            if (clip != null) {
                for (index in 0 until clip.itemCount) {
                    val uri = clip.getItemAt(index).uri
                    if (uri != null) {
                        val mimeType = imageMimeTypeForUri(uri)
                        if (mimeType != null) {
                            images.add(
                                mapOf(
                                    "mimeType" to mimeType,
                                    "bytes" to readUriBytes(uri),
                                ),
                            )
                        }
                    }
                }
            }
            result.success(images)
        } catch (error: Throwable) {
            result.error("CLIPBOARD_IMAGE_READ_ERROR", error.message, null)
        }
    }

    /** Resolves an Android content URI to a supported image MIME type. */
    private fun imageMimeTypeForUri(uri: Uri): String? {
        val mimeType = activity.contentResolver.getType(uri)?.trim()?.lowercase(Locale.US)
        if (mimeType == null || !mimeType.startsWith("image/")) {
            return null
        }
        return mimeType
    }

    /** Reads one Android content URI into a byte array. */
    private fun readUriBytes(uri: Uri): ByteArray {
        val stream =
            activity.contentResolver.openInputStream(uri)
                ?: throw IllegalStateException("Unable to open clipboard image: $uri")
        stream.use { input ->
            val output = ByteArrayOutputStream()
            input.copyTo(output)
            return output.toByteArray()
        }
    }

    /** Returns Android onboarding authorization states for the requested host. */
    private fun hostOnboardingPermissionSnapshot(call: MethodCall, result: MethodChannel.Result) {
        val hostId = call.argument<String>("hostId")
        if (hostId != "android") {
            result.error("INVALID_HOST", "Invalid onboarding host", null)
            return
        }
        runtimeHost.runBackground {
            try {
                val snapshot = onboardingPermissionSnapshot()
                activity.runOnUiThread { result.success(snapshot) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("PERMISSION_SNAPSHOT_ERROR", error.message, null)
                }
            }
        }
    }

    /** Starts an Android onboarding authorization request for the requested host. */
    private fun hostOnboardingRequestPermission(call: MethodCall, result: MethodChannel.Result) {
        val hostId = call.argument<String>("hostId")
        if (hostId != "android") {
            result.error("INVALID_HOST", "Invalid onboarding host", null)
            return
        }
        onboardingRequestPermission(call, result)
    }

    private fun androidRuntimePaths(result: MethodChannel.Result) {
        Thread {
            try {
                val response = runtimeHost.androidRuntimePathsMap()
                activity.runOnUiThread { result.success(response) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("RUNTIME_BRIDGE_ERROR", error.message, null)
                }
            }
        }.start()
    }

    /** Returns the platform default runtime and workspace roots. */
    private fun localRuntimeStorageDefaults(result: MethodChannel.Result) {
        result.success(runtimeHost.defaultStoragePathsMap())
    }

    /** Reads the client bootstrap record through the Rust startup Host. */
    private fun runtimeBootstrapRead(result: MethodChannel.Result) {
        runtimeHost.runBackground {
            try {
                val response =
                    OperitRuntimeNative.runtimeBootstrapRead(runtimeHost.defaultRuntimeRootPath())
                activity.runOnUiThread { result.success(response) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("RUNTIME_BOOTSTRAP_READ_ERROR", error.message, null)
                }
            }
        }
    }

    /** Writes the client bootstrap record through the Rust startup Host. */
    private fun runtimeBootstrapWrite(call: MethodCall, result: MethodChannel.Result) {
        val content = call.arguments as? String
        if (content == null) {
            result.error("INVALID_ARGS", "runtimeBootstrapWrite expects JSON text", null)
            return
        }
        runtimeHost.runBackground {
            try {
                val response =
                    OperitRuntimeNative.runtimeBootstrapWrite(
                        runtimeHost.defaultRuntimeRootPath(),
                        content,
                    )
                if (org.json.JSONObject(response).getBoolean("ok")) {
                    OperitDocumentManagement.notifyRootsChanged(activity)
                }
                activity.runOnUiThread { result.success(response) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("RUNTIME_BOOTSTRAP_WRITE_ERROR", error.message, null)
                }
            }
        }
    }

    /** Returns local runtime storage paths for requested roots. */
    private fun localRuntimeStoragePaths(call: MethodCall, result: MethodChannel.Result) {
        try {
            result.success(
                runtimeHost.storagePathsMap(
                    call.argument<String>("runtimeRoot"),
                    call.argument<String>("workspaceRoot"),
                ),
            )
        } catch (error: Throwable) {
            result.error("RUNTIME_STORAGE_PATHS_ERROR", error.message, null)
        }
    }

    /** Installs local runtime and workspace roots. */
    private fun setLocalRuntimeStorage(call: MethodCall, result: MethodChannel.Result) {
        val runtimeRoot = call.argument<String>("runtimeRoot")
        val workspaceRoot = call.argument<String>("workspaceRoot")
        try {
            require(!runtimeRoot.isNullOrBlank() && !workspaceRoot.isNullOrBlank()) { "Storage roots are required" }
            storageAccess.ensureRoots(runtimeRoot, workspaceRoot) { granted ->
                if (granted) {
                    applyLocalRuntimeStorage(runtimeRoot, workspaceRoot, result)
                } else {
                    result.error("STORAGE_PERMISSION_REQUIRED", activity.getString(app.operit.R.string.operit_allow_storage_access), null)
                }
            }
        } catch (error: Throwable) {
            result.error("RUNTIME_STORAGE_SET_ERROR", error.message, null)
        }
    }

    /** Applies roots after the required storage authorization has completed. */
    private fun applyLocalRuntimeStorage(runtimeRoot: String, workspaceRoot: String, result: MethodChannel.Result) {
        runtimeHost.runBackgroundAsync {
            try {
                runtimeHost.setStorageRoots(runtimeRoot, workspaceRoot)
                activity.runOnUiThread { result.success(null) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("RUNTIME_STORAGE_SET_ERROR", error.message, null)
                }
            }
        }
    }

    /** Starts the process-level local Core foreground service. */
    private fun startLocalCoreService(result: MethodChannel.Result) {
        try {
            OperitCoreService.start(activity.applicationContext)
            result.success(null)
        } catch (error: Throwable) {
            result.error("CORE_SERVICE_START_ERROR", error.message, null)
        }
    }

    /** Destroys the native Runtime and terminates the Android process cleanly. */
    private fun terminateApplication(result: MethodChannel.Result) {
        runtimeHost.runBackgroundAsync {
            try {
                runtimeHost.destroy()
                activity.stopService(
                    Intent(activity.applicationContext, OperitCoreService::class.java),
                )
                activity.runOnUiThread {
                    result.success(null)
                    activity.finishAndRemoveTask()
                    Process.killProcess(Process.myPid())
                }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("APPLICATION_TERMINATION_ERROR", error.message, null)
                }
            }
        }
    }

    /** Returns the latest native local-runtime startup stage. */
    private fun localRuntimeStartupStatus(result: MethodChannel.Result) {
        result.success(runtimeHost.runtimeStartupStatusMap())
    }

    /** Builds the Android onboarding authorization status snapshot. */
    private fun onboardingPermissionSnapshot(): Map<String, Any> {
        return mapOf(
            "android.fileManagement" to requirement(
                "android.fileManagement",
                activity.isExternalRuntime || storageAccess.isGranted(),
            ),
            "android.notifications" to requirement(
                "android.notifications",
                hasNotificationPermission(),
            ),
            "android.appList" to requirement(
                "android.appList",
                hasPackageQueryVisibilityPermission(),
            ),
            "android.usageStats" to requirement(
                "android.usageStats",
                hasUsageStatsPermission(),
            ),
            "android.writeSettings" to requirement(
                "android.writeSettings",
                canWriteSystemSettings(),
            ),
            "android.location" to requirement(
                "android.location",
                hasPermission(Manifest.permission.ACCESS_FINE_LOCATION),
            ),
            "android.bluetooth" to requirement(
                "android.bluetooth",
                hasBluetoothConnectPermission() && hasBluetoothScanPermission(),
            ),
            "android.overlay" to requirement("android.overlay", canDrawOverlays()),
            "android.defaultAssistant" to requirementWithStatus("android.defaultAssistant", assistantRole.status()),
            "android.accessibility" to requirementWithStatus("android.accessibility", accessibilitySetup.status()),
            "android.batteryOptimization" to requirement(
                "android.batteryOptimization",
                activity.isExternalRuntime || isIgnoringBatteryOptimizations(),
            ),
            "android.shizuku" to if (activity.isExternalRuntime) requirement("android.shizuku", true) else shizukuAuthorizationRequirement(),
            "android.root" to requirement(
                "android.root",
                activity.isExternalRuntime || AndroidPrivilegeAuthorization.isRootAuthorized(activity),
            ),
        )
    }

    /** Routes an Android onboarding authorization request to its native implementation. */
    private fun onboardingRequestPermission(call: MethodCall, result: MethodChannel.Result) {
        if (activity.isExternalRuntime && call.argument<String>("requirementId") in MODULE_GRANTED_REQUIREMENTS) {
            result.success(null)
            return
        }
        when (call.argument<String>("requirementId")) {
            "android.fileManagement" -> requestFileManagementPermission(result)
            "android.notifications" -> requestNotificationPermission(result)
            "android.appList" -> acknowledgeManifestManagedPermission(result)
            "android.usageStats" -> {
                openUsageAccessSettings()
                result.success(null)
            }
            "android.writeSettings" -> {
                openWriteSettings()
                result.success(null)
            }
            "android.location" -> requestRuntimePermissions(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION), result)
            "android.bluetooth" -> requestBluetoothPermissions(result)
            "android.overlay" -> {
                openOverlayPermissionSettings()
                result.success(null)
            }
            "android.defaultAssistant" -> assistantRole.request(result)
            "android.batteryOptimization" -> openBackgroundTaskSettings(result)
            "android.shizuku" -> requestShizukuAuthorization(result)
            "android.accessibility" -> {
                try {
                    accessibilitySetup.request { error ->
                        if (error == null) result.success(null)
                        else result.error("ACCESSIBILITY_SETUP_ERROR", error.message, null)
                    }
                } catch (error: Exception) {
                    result.error("ACCESSIBILITY_SETUP_ERROR", error.message, null)
                }
            }
            "android.root" -> requestRootAuthorization(call, result)
            else -> {
                result.error("INVALID_ONBOARDING_REQUIREMENT", "Invalid onboarding requirement", null)
                return
            }
        }
    }

    /** Returns the Shizuku authorization state without prompting the user. */
    private fun shizukuAuthorizationRequirement(): Map<String, Any> {
        val status =
            when (AndroidPrivilegeAuthorization.shizukuAuthorizationStatus()) {
                ShizukuAuthorizationStatus.Unavailable -> "Unavailable"
                ShizukuAuthorizationStatus.Missing -> "Missing"
                ShizukuAuthorizationStatus.Authorized -> "Satisfied"
            }
        return requirementWithStatus("android.shizuku", status)
    }

    /** Opens native backend management even when a service is already authorized or disconnected. */
    private fun requestShizukuAuthorization(result: MethodChannel.Result) {
        try {
            activity.startActivity(Intent(activity, EmbeddedShizukuActivity::class.java))
            result.success(null)
        } catch (error: Exception) {
            result.error("SHIZUKU_SETUP_ERROR", error.message, null)
        }
    }

    /** Verifies and records the user's explicit Root authorization. */
    private fun requestRootAuthorization(call: MethodCall, result: MethodChannel.Result) {
        try {
            val current = AndroidPrivilegeAuthorization.rootExecutionSettings(activity)
            val requestedMode = call.argument<String>("rootExecutionMode")
            val requestedCommand = call.argument<String>("suCommand")
            if (requestedMode == null && requestedCommand == null) {
                rootSetup.request(current) { settings ->
                    if (settings == null) result.success(null)
                    else authorizeRootSettings(settings, result)
                }
            } else {
                val mode = requestedMode?.let {
                    when (it) {
                        "auto" -> AndroidRootExecutionMode.Auto
                        "libsu" -> AndroidRootExecutionMode.ForceLibsu
                        "exec" -> AndroidRootExecutionMode.ForceExec
                        else -> throw IllegalArgumentException("unsupported Root execution mode: $it")
                    }
                } ?: current.mode
                authorizeRootSettings(AndroidRootExecutionSettings(mode, requestedCommand ?: current.suCommand), result)
            }
        } catch (error: Exception) {
            result.error("ROOT_PERMISSION_REQUEST_ERROR", error.message, null)
        }
    }

    /** Saves validated settings and verifies their Root identity on a Host worker. */
    private fun authorizeRootSettings(settings: AndroidRootExecutionSettings, result: MethodChannel.Result) {
        runtimeHost.runBackground {
            try {
                AndroidPrivilegeAuthorization.configureRootExecution(
                    activity, settings,
                )
                verifyRootAuthorization()
                activity.runOnUiThread { result.success(null) }
            } catch (error: Throwable) {
                activity.runOnUiThread {
                    result.error("ROOT_PERMISSION_REQUEST_ERROR", error.message, null)
                }
            }
        }
    }

    /** Uses the same automatic/forced transport policy as actual Root commands. */
    private fun verifyRootAuthorization() {
        val status = AndroidRootShell.checkAccess(
            AndroidPrivilegeAuthorization.rootExecutionSettings(activity),
            ROOT_AUTHORIZATION_TIMEOUT_MS,
        )
        AndroidPrivilegeAuthorization.setRootAuthorized(activity, status.granted)
        check(status.granted) {
            "Root authorization was not granted: ${status.diagnostics.joinToString("; ")}"
        }
    }

    /** Requests broad shared-storage access for Android file tools. */
    private fun requestFileManagementPermission(result: MethodChannel.Result) {
        try {
            storageAccess.request { result.success(null) }
        } catch (error: Throwable) {
            result.error("STORAGE_PERMISSION_REQUEST_ERROR", error.message, null)
        }
    }

    /** Routes settings results to the authorization flow that launched them. */
    fun onActivityResult(requestCode: Int): Boolean =
        assistantRole.onActivityResult(requestCode) ||
            accessibilitySetup.onActivityResult(requestCode) || storageAccess.onActivityResult(requestCode)

    /** Releases pending authorization setup when the runtime channel is detached. */
    fun clear() {
        accessibilitySetup.release()
        rootSetup.release()
    }

    /** Requests notification posting access required by Android task status surfaces. */
    private fun requestNotificationPermission(result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            result.success(null)
            return
        }
        requestRuntimePermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), result)
    }

    /** Acknowledges permissions controlled by the Android manifest rather than a user runtime dialog. */
    private fun acknowledgeManifestManagedPermission(result: MethodChannel.Result) {
        result.success(null)
    }

    fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ): Boolean {
        if (storageAccess.onRequestPermissionsResult(requestCode)) return true
        if (requestCode != ONBOARDING_PERMISSION_REQUEST_CODE) {
            return false
        }
        pendingPermissionResult?.success(null)
        pendingPermissionResult = null
        return true
    }

    private fun requestBluetoothPermissions(result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            result.success(null)
            return
        }
        requestRuntimePermissions(
            arrayOf(
                Manifest.permission.BLUETOOTH_CONNECT,
                Manifest.permission.BLUETOOTH_SCAN,
            ),
            result,
        )
    }

    private fun requestRuntimePermissions(permissions: Array<String>, result: MethodChannel.Result) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            result.success(null)
            return
        }
        val missing =
            permissions.filter { activity.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (missing.isEmpty()) {
            result.success(null)
            return
        }
        if (pendingPermissionResult != null) {
            result.error("PERMISSION_REQUEST_ACTIVE", "An onboarding permission request is already active", null)
            return
        }
        pendingPermissionResult = result
        activity.requestPermissions(missing.toTypedArray(), ONBOARDING_PERMISSION_REQUEST_CODE)
    }

    private fun openOverlayPermissionSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            val intent =
                Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:${activity.packageName}"),
                )
            activity.startActivity(intent)
        }
    }

    /** Lets the user choose the app's battery usage page or the Android exemption prompt. */
    private fun openBackgroundTaskSettings(result: MethodChannel.Result) {
        val exemption = Intent(
            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
            Uri.fromParts("package", activity.packageName, null),
        )
        val open: (Intent) -> Unit = { intent ->
            try {
                activity.startActivity(intent)
                result.success(null)
            } catch (error: ActivityNotFoundException) {
                result.error("BACKGROUND_SETTINGS_UNAVAILABLE", error.message, null)
            }
        }
        val batteryUsage = appBatteryUsageIntent(activity)
        if (batteryUsage == null) {
            open(exemption)
            return
        }

        val choices = arrayOf(
            activity.getText(R.string.background_battery_usage),
            activity.getText(R.string.background_ignore_optimization),
        )
        activity.materialDialogBuilder()
            .setTitle(R.string.background_task_settings)
            .setItems(choices) { _, selected ->
                open(if (selected == 0) batteryUsage else exemption)
            }
            .setOnCancelListener { result.success(null) }
            .show()
    }

    /** Opens Android usage-access settings for app foreground-time statistics. */
    private fun openUsageAccessSettings() {
        val intent = Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS)
        activity.startActivity(intent)
    }

    /** Opens Android write-settings access for system setting mutations. */
    private fun openWriteSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            val intent =
                Intent(
                    Settings.ACTION_MANAGE_WRITE_SETTINGS,
                    Uri.parse("package:${activity.packageName}"),
                )
            activity.startActivity(intent)
        }
    }

    private fun hasBluetoothConnectPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return true
        }
        return hasPermission(Manifest.permission.BLUETOOTH_CONNECT)
    }

    private fun hasBluetoothScanPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return true
        }
        return hasPermission(Manifest.permission.BLUETOOTH_SCAN)
    }

    /** Returns whether Android notification posting access is available. */
    private fun hasNotificationPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return true
        }
        return hasPermission(Manifest.permission.POST_NOTIFICATIONS)
    }

    /** Returns whether package visibility for Android app listing is granted by the manifest. */
    private fun hasPackageQueryVisibilityPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return true
        }
        return hasPermission(Manifest.permission.QUERY_ALL_PACKAGES)
    }

    /** Returns whether Android usage-access statistics are available to this app. */
    private fun hasUsageStatsPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.LOLLIPOP) {
            return true
        }
        val appOps = activity.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
        val mode =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                appOps.unsafeCheckOpNoThrow(
                    AppOpsManager.OPSTR_GET_USAGE_STATS,
                    android.os.Process.myUid(),
                    activity.packageName,
                )
            } else {
                appOps.checkOpNoThrow(
                    AppOpsManager.OPSTR_GET_USAGE_STATS,
                    android.os.Process.myUid(),
                    activity.packageName,
                )
            }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    /** Returns whether Android system settings can be modified by this app. */
    private fun canWriteSystemSettings(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return true
        }
        return Settings.System.canWrite(activity)
    }

    private fun hasPermission(permission: String): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return true
        }
        return activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }

    private fun canDrawOverlays(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return true
        }
        return Settings.canDrawOverlays(activity)
    }

    private fun isIgnoringBatteryOptimizations(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) {
            return true
        }
        val powerManager = activity.getSystemService(Context.POWER_SERVICE) as PowerManager
        return powerManager.isIgnoringBatteryOptimizations(activity.packageName)
    }

    /** Builds an onboarding requirement payload from a satisfied flag. */
    private fun requirement(id: String, satisfied: Boolean): Map<String, Any> {
        return requirementWithStatus(id, if (satisfied) "Satisfied" else "Missing")
    }

    /** Builds an onboarding requirement payload from a native status value. */
    private fun requirementWithStatus(id: String, status: String): Map<String, Any> {
        return mapOf(
            "id" to id,
            "status" to status,
        )
    }

    private companion object {
        private val MODULE_GRANTED_REQUIREMENTS = setOf(
            "android.fileManagement", "android.root", "android.shizuku", "android.batteryOptimization",
        )
        private const val ONBOARDING_PERMISSION_REQUEST_CODE = 2407
        private const val ROOT_AUTHORIZATION_TIMEOUT_MS = 30_000L
    }
}
