package app.operit

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Rect
import android.hardware.display.DisplayManager
import android.util.DisplayMetrics
import android.view.Display
import app.operit.core.tools.system.MediaProjectionCaptureManager
import android.util.Base64
import java.io.ByteArrayOutputStream
import app.operit.accessibility.IUiAutomationProvider
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/** Selects the authorized Android UI provider behind the platform-neutral Host. */
internal class AndroidUiAutomation(
    private val context: Context,
    private val uiServer: AndroidUiServer,
    private val projection: () -> MediaProjectionCaptureManager,
    private val capturePrimary: () -> ByteArray,
) {
    private val lock = Any()
    private val operationLock = Any()
    private var connection: ProviderConnection? = null
    private var released = false
    private var selectedWindowId: String? = null
    private var manualControl: String? = null
    @Volatile private var manualPrivileged: Boolean? = null
    private val videoLock = Any()
    private var videoProjection: MediaProjectionCaptureManager? = null
    private var displayVideo: AndroidDisplayVideo? = null

    /** Confirms that Android exposed the launched application on the exact hosted display. */
    fun launch(component: String) = synchronized(operationLock) {
        val window = uiServer.launch(component)
        val deadline = SystemClock.uptimeMillis() + 6000
        try {
            while (true) {
                val windows = readProviderResponse(JSONObject().put("operation", "list_windows").put("parameters", JSONObject()))
                    .getJSONArray("windows").objects()
                if (windows.any { it.getInt("displayId") == window.getInt("displayId") &&
                        it.getString("packageName") == window.getString("packageName") }) return@synchronized
                check(SystemClock.uptimeMillis() < deadline) { "Android did not expose the launched application on its requested display" }
                SystemClock.sleep(50)
            }
        } catch (error: Exception) {
            try { uiServer.closePackage(window.getString("packageName")) }
            catch (cleanupError: Exception) { error.addSuppressed(cleanupError) }
            throw error
        }
    }

    /** Associates every asynchronous service callback with its own binding. */
    private class ProviderConnection : ServiceConnection {
        val ready = CountDownLatch(1)
        @Volatile var service: IUiAutomationProvider? = null

        /** Publishes the companion's versioned Binder endpoint. */
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            service = IUiAutomationProvider.Stub.asInterface(binder)
            ready.countDown()
        }

        /** Invalidates a disconnected endpoint. */
        override fun onServiceDisconnected(name: ComponentName) { service = null }

        /** Completes a rejected binding without waiting for the deadline. */
        override fun onNullBinding(name: ComponentName) { ready.countDown() }

        /** Invalidates a binding whose companion was replaced. */
        override fun onBindingDied(name: ComponentName) { service = null; ready.countDown() }
    }

    /** Connects to the Operit2 companion and checks its explicit wire version. */
    private fun requireProvider(): IUiAutomationProvider {
        val binding = synchronized(lock) {
            check(!released) { "UI automation owner has been released" }
            connection?.service?.let { if (it.asBinder().isBinderAlive) return it }
            val pending = ProviderConnection()
            connection?.let { context.unbindService(it) }
            connection = null
            val intent = Intent().setComponent(ComponentName(BuildConfig.OPERIT_ACCESSIBILITY_PACKAGE, "app.operit.accessibility.UiAutomationBinderService"))
            check(context.bindService(intent, pending, Context.BIND_AUTO_CREATE)) {
                "UI_PERMISSION_DENIED: " + context.getString(app.operit.R.string.operit_enable_accessibility_in_settings)
            }
            connection = pending
            pending
        }
        try {
            check(binding.ready.await(5, TimeUnit.SECONDS)) { "UI_TIMEOUT: Operit2 Accessibility connection timed out" }
            return synchronized(lock) {
                check(!released && connection === binding) { "UI automation owner has been released" }
                val service = binding.service ?: error("UI_PERMISSION_DENIED: Operit2 Accessibility rejected the connection")
                check(service.protocolVersion == 4) { "UI_UNSUPPORTED: Update Operit2 Accessibility through the UI automation grant action" }
                service
            }
        } catch (error: Exception) {
            synchronized(lock) {
                if (connection === binding) { context.unbindService(binding); connection = null }
            }
            throw error
        }
    }

    /** Reads binary output while allowing close and feedback to acquire the owner lock. */
    fun nextVideo(id: String): ByteArray {
        val owners = synchronized(videoLock) { Pair(displayVideo, videoProjection) }
        return owners.first?.next(id) ?: checkNotNull(owners.second) { "Video session has ended" }.nextVideo(id)
    }

    /** Reads the full streamed response and preserves native provider failures. */
    fun execute(request: JSONObject): JSONObject {
        if (request.getString("operation") == "list_displays") {
            if (uiServer.isAuthorized()) return uiServer.executeAutomation(request)
            val displays = JSONArray()
            for (display in context.getSystemService(DisplayManager::class.java).displays) {
                if (display.displayId != Display.DEFAULT_DISPLAY) continue
                val metrics = DisplayMetrics().also { display.getRealMetrics(it) }
                displays.put(JSONObject().put("displayId", display.displayId.toString()).put("title", display.name)
                    .put("width", metrics.widthPixels).put("height", metrics.heightPixels)
                    .put("isPrimary", true))
            }
            return JSONObject().put("displays", displays)
        }
        if (request.getString("operation") in setOf("open_surface_video", "update_surface_video", "close_surface_video")) {
            return executeVideo(request)
        }
        if (request.getString("operation") == "capture_surface") return executeSurfaceRequest(request)
        return executeOperation(request)
    }

    /** Routes native video work independently from accessibility input and AI selection locks. */
    private fun executeVideo(request: JSONObject): JSONObject = synchronized(videoLock) {
        val params = request.getJSONObject("parameters")
        when (request.getString("operation")) {
            "open_surface_video" -> {
                check(videoProjection?.hasActiveVideo() != true && displayVideo?.active != true) { "Another page streams this Android device" }
                displayVideo = null
                val target = if (params.isNull("target_window_id")) null else params.getString("target_window_id")
                val explicitDisplay = target?.startsWith("display:") == true
                val hosted = target?.let { id -> uiServer.windows().objects().singleOrNull { it.getString("windowId") == id } }
                if (hosted != null || uiServer.isAuthorized()) {
                    val source = hosted ?: uiServer.prepareVideo(target)
                    val video = try { AndroidDisplayVideo(context, uiServer, source, params.getJSONObject("config")) }
                    catch (error: Throwable) {
                        try { uiServer.detachVideoSurface(source.getString("windowId")) }
                        catch (cleanup: Throwable) { error.addSuppressed(cleanup) }
                        throw error
                    }
                    displayVideo = video
                    video.description()
                } else {
                    check(!explicitDisplay) { "UI_PERMISSION_DENIED: Remote secondary display capture requires authorized shell or Root access" }
                    val bounds = target?.let { id ->
                        val frame = readProviderResponse(JSONObject().put("operation", "get_window_frame")
                            .put("parameters", JSONObject().put("window_id", id)))
                        Rect(frame.getInt("left"), frame.getInt("top"), frame.getInt("left") + frame.getInt("width"),
                            frame.getInt("top") + frame.getInt("height"))
                    }
                    val manager = projection()
                    val session = manager.openVideo(bounds, params.getJSONObject("config"))
                    videoProjection = manager
                    session
                }
            }
            "update_surface_video" -> {
                val id = params.getString("session_id"); val feedback = params.getJSONObject("feedback")
                val display = displayVideo
                if (display != null) display.update(id, feedback)
                else checkNotNull(videoProjection) { "Video session has ended" }.updateVideo(id, feedback)
                JSONObject()
            }
            "close_surface_video" -> {
                val id = params.getString("session_id")
                if (displayVideo != null) {
                    if (displayVideo?.id == id) { displayVideo?.close(); displayVideo = null }
                } else { videoProjection?.closeVideo(id); videoProjection = null }
                JSONObject()
            }
            else -> error("Unknown native video operation")
        }
    }

    /** Describes input supported by the selected Android provider. */
    private fun systemKeys(): JSONArray {
        val keys = mutableListOf("BACK", "HOME", "RECENTS", "ENTER", "BACKSPACE", "DELETE", "LEFT", "RIGHT", "NOTIFICATIONS", "QUICK_SETTINGS")
        if (uiServer.isAuthorized()) keys.addAll(listOf("SPACE", "TAB", "ESCAPE", "UP", "DOWN"))
        return JSONArray(keys)
    }

    private fun scrollGesture(params: JSONObject, target: JSONObject): JSONObject {
        // Resolve the same window/display as any other gesture. Both Android
        // providers already support swipes on an explicit display.
        val (width, height) = if (target.has("window_id")) {
            val bounds = readProviderResponse(JSONObject().put("operation", "get_window_frame").put("parameters", target))
            bounds.getInt("width") to bounds.getInt("height")
        } else {
            val display = context.getSystemService(DisplayManager::class.java)
                .getDisplay(target.optInt("display_id", Display.DEFAULT_DISPLAY))
            val metrics = DisplayMetrics().also { checkNotNull(display).getRealMetrics(it) }
            metrics.widthPixels to metrics.heightPixels
        }
        return scrollGesture(params, width, height)
    }

    /** Move the finger opposite the viewport, keeping the original hit inside the pane. */
    private fun scrollGesture(params: JSONObject, width: Int, height: Int): JSONObject {
        require(params.has("x") == params.has("y")) { "Scroll requires both coordinates" }
        val x = if (params.has("x")) params.getDouble("x") else width * 0.5
        val y = if (params.has("y")) params.getDouble("y") else height * 0.5
        require(x >= 0 && x < width && y >= 0 && y < height) { "UI_INVALID_COORDINATES: Scroll point outside the target" }
        val (dx, dy) = when (params.getString("direction")) {
            "down" -> 0.0 to -height * 0.4
            "up" -> 0.0 to height * 0.4
            "right" -> -width * 0.4 to 0.0
            "left" -> width * 0.4 to 0.0
            else -> error("Invalid scroll direction")
        }
        val endX = (x + dx).coerceIn(0.0, width - 1.0)
        val endY = (y + dy).coerceIn(0.0, height - 1.0)
        require(kotlin.math.abs(endX - x) + kotlin.math.abs(endY - y) >= 16) {
            "Insufficient room to scroll. Choose a point farther from the edge."
        }
        return JSONObject(params.toString()).apply {
            remove("direction"); remove("x"); remove("y")
            put("start_x", x); put("start_y", y); put("end_x", endX); put("end_y", endY)
            put("duration", 260)
        }
    }

    /** Serializes selection, control acquisition and input without holding capture behind input. */
    private fun executeOperation(request: JSONObject): JSONObject = synchronized(operationLock) {
        val operation = request.getString("operation")
        val parameters = JSONObject(request.getJSONObject("parameters").toString())
        if (operation == "surface_capabilities") {
            check(Build.VERSION.SDK_INT >= 30) { "Remote device capture requires Android 11 or later" }
            return@synchronized JSONObject().put("maxFps", 60).put("physicalKeyboard", uiServer.isAuthorized())
                .put("systemKeys", systemKeys()).put("textMode", "insert")
        }
        if (operation == "begin_surface_control") {
            check(manualControl == null) { "UI_BUSY: Another page already controls this device" }
            val privileged = uiServer.isAuthorized()
            readSelectedProvider(JSONObject().put("operation", if (privileged) "begin_surface_control" else "release_surface_input")
                .put("parameters", JSONObject()), privileged)
            manualPrivileged = privileged
            manualControl = java.util.UUID.randomUUID().toString()
            return@synchronized JSONObject().put("controlId", manualControl)
        }
        if (operation == "end_surface_control") {
            if (manualControl != parameters.getString("control_id")) return@synchronized JSONObject()
            try { readProviderResponse(JSONObject().put("operation", if (manualPrivileged == true) "end_surface_control" else "release_surface_input")
                .put("parameters", JSONObject())) }
            finally { manualControl = null; manualPrivileged = null }
            return@synchronized JSONObject()
        }
        if (operation == "capture_surface" || operation == "interact_surface") {
            if (operation == "interact_surface") {
                check(manualControl != null && manualControl == parameters.getString("control_id")) { "This manual control lease has ended" }
            }
            return@synchronized executeSurfaceRequest(request)
        }
        if (manualControl != null && operation !in setOf("list_windows", "get_page_info", "capture_screenshot")) {
            error("UI_BUSY: A user is controlling this device; release manual control before UI automation continues")
        }
        if (operation == "focus_window" && !parameters.has("window_id")) {
            if (parameters.optBoolean("close_windows", false)) uiServer.closeWindows()
            selectedWindowId = null
            return@synchronized JSONObject()
        }
        if (operation == "capture_screenshot" && !parameters.has("window_id") && selectedWindowId == null && !uiServer.isAuthorized()) {
            return@synchronized JSONObject().put("pngBase64", Base64.encodeToString(capturePrimary(), Base64.NO_WRAP))
        }
        val hosted = uiServer.windows().objects().associateBy { it.getInt("displayId") }
        if (operation == "list_windows") {
            val result = readProviderResponse(request)
            val native = result.getJSONArray("windows").objects()
            val windows = JSONArray()
            val chromeIds = hosted.values.map { it.getString("chromeWindowId") }.toSet()
            native.filter { !hosted.containsKey(it.getInt("displayId")) && it.getString("windowId") !in chromeIds }.forEach { window ->
                window.remove("displayId")
                window.remove("applicationLayer")
                windows.put(window)
            }
            hosted.forEach { (displayId, overlay) ->
                val active = native.filter { it.optInt("displayId", -1) == displayId }
                // Keep the display's stable ID while an installer or chooser covers its owner.
                active.filter { it.has("applicationLayer") }.maxByOrNull { it.getInt("applicationLayer") }?.let { top ->
                    val pkg = top.optString("packageName")
                    if (pkg.isNotBlank() && pkg != overlay.getString("packageName")) {
                        overlay.put("packageName", pkg).put("title", top.optString("title").ifBlank { pkg })
                    }
                }
                val width = overlay.getInt("sourceWidth")
                val height = overlay.getInt("sourceHeight")
                overlay.put("inputBounds", "[0,0][$width,$height]")
                overlay.put("isActive", active.any { it.getBoolean("isActive") })
                    .put("isFocused", active.any { it.getBoolean("isFocused") })
                overlay.remove("displayId")
                overlay.remove("chromeWindowId")
                windows.put(overlay)
            }
            val virtualDisplay = when {
                hosted.values.any { it.getString("windowId") == selectedWindowId } -> "selected"
                hosted.isNotEmpty() -> "open"
                !uiServer.isAuthorized() -> "unavailable"
                !android.provider.Settings.canDrawOverlays(context) -> "needsOverlay"
                else -> "available"
            }
            return@synchronized JSONObject().put("windows", windows).put("virtualDisplay", virtualDisplay)
        }
        if (operation != "focus_window" && !parameters.has("window_id")) {
            selectedWindowId?.let { parameters.put("window_id", it) }
        }
        val targetId = parameters.optString("window_id").takeIf { it.isNotEmpty() }
        if (operation == "capture_screenshot" && Build.VERSION.SDK_INT < 30) {
            val frame = readProviderResponse(JSONObject().put("operation", "get_window_frame").put("parameters", parameters))
            val bytes = capturePrimary()
            val bitmap = checkNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size)) { "Android returned an invalid primary screenshot" }
            try {
                val cropped = Bitmap.createBitmap(bitmap, frame.getInt("left"), frame.getInt("top"), frame.getInt("width"), frame.getInt("height"))
                try {
                    val output = ByteArrayOutputStream()
                    check(cropped.compress(Bitmap.CompressFormat.PNG, 100, output)) { "Android could not encode the selected window screenshot" }
                    return@synchronized JSONObject().put("pngBase64", Base64.encodeToString(output.toByteArray(), Base64.NO_WRAP))
                } finally { if (cropped !== bitmap) cropped.recycle() }
            } finally { bitmap.recycle() }
        }
        val virtual = hosted.values.singleOrNull { it.getString("windowId") == targetId }
        if (virtual != null) {
            // Hosted input and capture address the display directly, even without a focusable node.
            if (operation == "focus_window") {
                selectedWindowId = checkNotNull(targetId)
                return@synchronized JSONObject()
            }
            val displayId = virtual.getInt("displayId")
            parameters.remove("window_id")
            parameters.put("display_id", displayId)
        }
        if (operation == "scroll") {
            val gesture = scrollGesture(parameters, parameters)
            return@synchronized readProviderResponse(JSONObject().put("operation", "swipe").put("parameters", gesture))
        }
        val result = readProviderResponse(JSONObject().put("operation", operation).put("parameters", parameters))
        if (operation == "focus_window") selectedWindowId = checkNotNull(targetId)
        if (virtual != null && operation == "get_page_info") result.put("windowId", targetId)
        if (operation == "get_page_info" && targetId != null) selectedWindowId = targetId
        if (operation == "get_page_info") {
            result.optJSONObject("uiElements")?.let { root ->
                val properties = root.optJSONObject("properties") ?: JSONObject().also { root.put("properties", it) }
                properties.put("systemKeys", systemKeys())
            }
        }
        result.remove("displayId")
        result
    }

    /** Resolves explicit native/virtual targets without reading or mutating the AI selection. */
    private fun executeSurfaceRequest(request: JSONObject): JSONObject {
        val parameters = request.getJSONObject("parameters")
        val target = if (parameters.isNull("target_window_id")) null else parameters.getString("target_window_id")
        val mapped = JSONObject(parameters.toString()).apply {
            remove("target_window_id")
            if (target != null) {
                val hosted = uiServer.windows().objects().singleOrNull { it.getString("windowId") == target }
                if (target.startsWith("display:")) {
                    check(uiServer.isAuthorized()) { "UI_PERMISSION_DENIED: Remote secondary display access requires authorized shell or Root access" }
                    put("display_id", target.substring(8).toInt())
                } else if (hosted != null) put("display_id", hosted.getInt("displayId")) else put("window_id", target)
            }
        }
        // Translate semantic actions only. Raw wheel events retain their original deltas.
        mapped.optJSONArray("inputs")?.objects()?.forEach { input ->
            if (input.optString("type") == "action") {
                val action = input.getJSONObject("action")
                if (action.getString("operation") == "scroll") {
                    val gesture = scrollGesture(action.getJSONObject("parameters"), mapped)
                    action.put("operation", "swipe").put("parameters", gesture)
                }
            }
        }
        return readProviderResponse(JSONObject().put("operation", request.getString("operation")).put("parameters", mapped))
    }

    /** Iterates Android's JSON arrays without leaking platform metadata into shared contracts. */
    private fun JSONArray.objects(): List<JSONObject> = List(length()) { getJSONObject(it) }

    /** Selects one authorized provider before dispatch; a failed privileged call stays an error. */
    private fun readProviderResponse(request: JSONObject): JSONObject =
        readSelectedProvider(request, manualPrivileged ?: uiServer.isAuthorized())

    /** Keeps one manual lease on its selected backend and propagates its failures. */
    private fun readSelectedProvider(request: JSONObject, privileged: Boolean): JSONObject =
        if (privileged) uiServer.executeAutomation(request)
        else readResponse(requireProvider(), request)

    /** Reads a response from a specific binding without reconnecting mid-operation. */
    private fun readResponse(provider: IUiAutomationProvider, request: JSONObject): JSONObject {
        val descriptor = provider.execute(request.toString())
            ?: error("Operit2 Accessibility returned no response stream")
        val response = ParcelFileDescriptor.AutoCloseInputStream(descriptor).bufferedReader(Charsets.UTF_8)
            .use { JSONObject(it.readText()) }
        check(response.getBoolean("success")) { response.getString("error") }
        return response.getJSONObject("data")
    }

    /** Releases only the binding owned by this adapter. */
    fun release() {
        synchronized(videoLock) {
            try { displayVideo?.close() }
            finally { displayVideo = null; videoProjection?.release(); videoProjection = null }
        }
        synchronized(lock) {
            released = true
            connection?.let { context.unbindService(it); it.service = null; it.ready.countDown() }
            connection = null
        }
    }
}
