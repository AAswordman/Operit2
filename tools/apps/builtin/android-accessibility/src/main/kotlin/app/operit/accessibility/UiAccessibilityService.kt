package app.operit.accessibility

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Intent
import android.graphics.Path
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Display
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/** Owns Android native window discovery, complete accessibility trees and input. */
class UiAccessibilityService : AccessibilityService() {
    private var lastScreenshotAt = 0L
    private val screenshotExecutor = Executors.newSingleThreadExecutor()
    companion object {
        @Volatile var connected: UiAccessibilityService? = null
            private set
    }

    /** Publishes the instance after Android has authorized and connected it. */
    override fun onServiceConnected() { super.onServiceConnected(); connected = this }

    /** Reads window metadata live instead of caching accessibility events. */
    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    /** Feedback interruption does not revoke the service connection. */
    override fun onInterrupt() = Unit

    /** Invalidates the endpoint when Android disconnects the service. */
    override fun onUnbind(intent: Intent?): Boolean {
        if (connected === this) connected = null
        return super.onUnbind(intent)
    }

    /** Removes a destroyed instance before another client operation can use it. */
    override fun onDestroy() { if (connected === this) connected = null; screenshotExecutor.shutdown(); super.onDestroy() }

    /** Dispatches the structured operations shared by every Operit UI Host. */
    fun execute(request: JSONObject): JSONObject {
        val params = request.getJSONObject("parameters")
        val windowId = if (params.has("window_id")) params.getString("window_id") else null
        val displayId = if (params.has("display_id")) params.getInt("display_id") else Display.DEFAULT_DISPLAY
        when (val operation = request.getString("operation")) {
            "capture_surface" -> {
                if (windowId == null && !params.has("display_id")) return captureSurface(Display.DEFAULT_DISPLAY, null, null, params)
                return withWindow(windowId, displayId) { window ->
                    captureSurface(displayIdOf(window), if (windowId != null) Rect().also { window.getBoundsInScreen(it) } else null,
                        if (windowId != null) window.id else null, params)
                }
            }
            "interact_surface" -> {
                val inputs = params.getJSONArray("inputs")
                for (index in 0 until inputs.length()) {
                    val event = inputs.getJSONObject(index)
                    when (event.getString("type")) {
                        "pointer" -> {
                            if ((windowId != null || params.has("display_id")) && event.getString("phase") == "down") focusWindow(windowId, displayId)
                            val origin = if (windowId == null) Rect() else withWindow(windowId, displayId) { window -> windowOrigin(window, true) }
                            if (windowId != null) require(event.getDouble("x") in 0.0..<origin.width().toDouble() && event.getDouble("y") in 0.0..<origin.height().toDouble()) { "Pointer is outside the requested window" }
                            val targetDisplay = if (windowId == null) displayId else withWindow(windowId, displayId, ::displayIdOf)
                            surfacePointer(event, origin, targetDisplay)
                        }
                        "scroll" -> {
                            if (windowId != null || params.has("display_id")) focusWindow(windowId, displayId)
                            val startX = event.getDouble("x")
                            val startY = event.getDouble("y")
                            val bounds = if (windowId == null) resources.displayMetrics.let { Rect(0, 0, it.widthPixels, it.heightPixels) }
                                else withWindow(windowId, displayId) { window -> Rect().also { window.getBoundsInScreen(it) } }
                            val gesture = JSONObject(params.toString()).apply {
                                put("start_x", startX); put("start_y", startY)
                                put("end_x", (startX - event.getDouble("dx")).coerceIn(0.0, (bounds.width() - 1).toDouble()))
                                put("end_y", (startY - event.getDouble("dy")).coerceIn(0.0, (bounds.height() - 1).toDouble()))
                                put("duration", 150)
                            }
                            execute(JSONObject().put("operation", "swipe").put("parameters", gesture))
                        }
                        "text" -> editSurfaceText(windowId, displayId, text = event.getString("text"))
                        "key" -> {
                            if (!event.getBoolean("down")) continue
                            val usage = event.getInt("usage")
                            if (usage in setOf(40, 42, 76, 79, 80)) {
                                editSurfaceText(windowId, displayId, usage = usage)
                                continue
                            }
                            val key = when (usage) {
                                41 -> "BACK"
                                74 -> "HOME"
                                else -> error("UI_UNSUPPORTED_KEY: Android Accessibility supports navigation keys and explicit text input; physical keyboard injection requires a privileged input provider")
                            }
                            execute(JSONObject().put("operation", "press_key").put("parameters", JSONObject(params.toString()).put("key_code", key)))
                        }
                        "release" -> releaseSurfaceInput()
                        "action" -> {
                            val action = event.getJSONObject("action")
                            val targetParams = JSONObject(action.getJSONObject("parameters").toString())
                            if (windowId != null) targetParams.put("window_id", windowId)
                            if (params.has("display_id")) targetParams.put("display_id", displayId)
                            execute(JSONObject().put("operation", action.getString("operation")).put("parameters", targetParams))
                        }
                        else -> error("Unknown device surface input")
                    }
                }
                return JSONObject()
            }
            "release_surface_input" -> { releaseSurfaceInput(); return JSONObject() }
            "list_windows" -> {
                val result = JSONArray()
                val entries = nativeWindows()
                try { entries.forEach { result.put(describeWindow(it)) } }
                finally { entries.forEach { it.recycle() } }
                return JSONObject().put("windows", result)
            }
            "get_page_info" -> return withWindow(windowId, displayId) { window ->
                val root = window.root ?: error("UI_NOT_READY: The selected Android window has no accessible root")
                try {
                    JSONObject().put("windowId", window.id.toString())
                        .put("displayId", displayIdOf(window))
                        .put("packageName", root.packageName?.toString() ?: "")
                        .put("activityName", window.title?.toString() ?: "")
                        .put("scope", if (windowId != null || params.has("display_id")) "window" else "desktop")
                        .put("truncated", false).put("uiElements", readNode(root, windowOrigin(window, windowId != null)))
                } finally { root.recycle() }
            }
            "get_window_frame" -> return withWindow(windowId, displayId) { window ->
                val rect = Rect().also { window.getBoundsInScreen(it) }
                JSONObject().put("left", rect.left).put("top", rect.top).put("width", rect.width()).put("height", rect.height())
            }
            "capture_screenshot" -> return withWindow(windowId, displayId) { window ->
                captureSurface(displayIdOf(window), if (windowId != null) Rect().also { window.getBoundsInScreen(it) } else null,
                    if (windowId != null) window.id else null)
            }
            // Selection validates identity only. Manual keyboard routing still uses focusWindow.
            "focus_window" -> withWindow(windowId, displayId) { Unit }
            "tap", "long_press", "swipe" -> {
                val origin = withWindow(windowId, displayId) { window -> windowOrigin(window, windowId != null) }
                if (windowId != null) {
                    val coordinates = if (operation == "swipe") listOf("start_x" to "start_y", "end_x" to "end_y") else listOf("x" to "y")
                    coordinates.forEach { (xKey, yKey) ->
                        require(params.getDouble(xKey) >= 0 && params.getDouble(xKey) < origin.width() &&
                            params.getDouble(yKey) >= 0 && params.getDouble(yKey) < origin.height()) {
                            "UI_INVALID_COORDINATES: Input coordinate is outside the selected window"
                        }
                    }
                }
                val path = Path()
                val duration: Long
                if (operation == "swipe") {
                    path.moveTo(params.getDouble("start_x").toFloat() + origin.left, params.getDouble("start_y").toFloat() + origin.top)
                    path.lineTo(params.getDouble("end_x").toFloat() + origin.left, params.getDouble("end_y").toFloat() + origin.top)
                    duration = params.getLong("duration")
                } else {
                    val x = params.getDouble("x").toFloat() + origin.left
                    val y = params.getDouble("y").toFloat() + origin.top
                    path.moveTo(x, y); path.lineTo(x, y)
                    duration = if (operation == "tap") 50 else 600
                }
                require(duration in 1..60000) { "Gesture duration must be between 1 and 60000 milliseconds" }
                val targetDisplay = withWindow(windowId, displayId) { window ->
                    if (windowId != null) {
                        val bounds = Rect().also { window.getBoundsInScreen(it) }
                        check(bounds == origin) { "UI_INPUT_REJECTED: The selected window moved before input" }
                        if (Build.VERSION.SDK_INT >= 30) {
                            val visible = android.graphics.Region().also { window.getRegionInScreen(it) }
                            val x = if (operation == "swipe") "start_x" else "x"
                            val y = if (operation == "swipe") "start_y" else "y"
                            check(visible.contains(origin.left + params.getDouble(x).toInt(), origin.top + params.getDouble(y).toInt())) {
                                "UI_INPUT_REJECTED: The selected window is obscured at the gesture start"
                            }
                        }
                    }
                    displayIdOf(window)
                }
                performGesture(path, duration, targetDisplay)
            }
            "set_input_text" -> withWindow(windowId, displayId) { window ->
                val root = window.root ?: error("UI_NOT_READY: The active Android window has no accessible root")
                try {
                    val matches = mutableListOf<AccessibilityNodeInfo>()
                    try {
                        findInputs(root, if (params.has("resource_id")) params.getString("resource_id") else null, matches)
                        check(matches.size == 1) { "UI_INPUT_TARGET: Select one unique editable input by resource_id or input focus" }
                        val arguments = Bundle().apply {
                            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, params.getString("text"))
                        }
                        check(matches.single().performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)) { "UI_INPUT_REJECTED: Android rejected text input" }
                    } finally { matches.forEach { it.recycle() } }
                } finally { root.recycle() }
            }
            "press_key" -> {
                val editKey = when (params.getString("key_code").uppercase()) {
                    "ENTER" -> 40
                    "BACKSPACE" -> 42
                    "DELETE" -> 76
                    "RIGHT" -> 79
                    "LEFT" -> 80
                    else -> null
                }
                if (editKey != null) {
                    editSurfaceText(windowId, displayId, usage = editKey)
                    return JSONObject()
                }
                check(withWindow(windowId, displayId, ::displayIdOf) == Display.DEFAULT_DISPLAY) { "UI_UNSUPPORTED_KEY: Global keys require the primary display" }
                val action = when (params.getString("key_code").uppercase()) {
                    "BACK", "KEYCODE_BACK" -> GLOBAL_ACTION_BACK
                    "HOME", "KEYCODE_HOME" -> GLOBAL_ACTION_HOME
                    "RECENTS" -> GLOBAL_ACTION_RECENTS
                    "NOTIFICATIONS" -> GLOBAL_ACTION_NOTIFICATIONS
                    "QUICK_SETTINGS" -> GLOBAL_ACTION_QUICK_SETTINGS
                    else -> error("UI_UNSUPPORTED_KEY: Android supports BACK, HOME, RECENTS, NOTIFICATIONS and QUICK_SETTINGS global keys")
                }
                check(performGlobalAction(action)) { "UI_INPUT_REJECTED: Android rejected the global key action" }
            }
            else -> error("Unknown UI operation: $operation")
        }
        return JSONObject()
    }

    /** Inserts at the focused caret and preserves text outside the current selection. */
    private fun editSurfaceText(windowId: String?, displayId: Int, text: String = "", usage: Int? = null) {
        withWindow(windowId, displayId) { window ->
            val root = window.root ?: error("UI_NOT_READY: The selected Android window has no accessible root")
            try {
                val node = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
                    ?: error("UI_INPUT_TARGET: Select an editable field on the controlled device")
                try {
                    check(node.isEditable) { "UI_INPUT_TARGET: The focused Android element is not editable" }
                    if (usage == 40) {
                        check(Build.VERSION.SDK_INT >= 30) { "Remote IME actions require Android 11 or later" }
                        check(node.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)) { "Android rejected the Enter action" }
                        return@withWindow
                    }
                    val current = node.text?.toString().orEmpty()
                    val start = minOf(node.textSelectionStart, node.textSelectionEnd)
                    val end = maxOf(node.textSelectionStart, node.textSelectionEnd)
                    check(start in 0..current.length && end in start..current.length) { "Android did not expose the focused text selection" }
                    val from = when {
                        start != end -> start
                        usage == 42 && start > 0 -> Character.offsetByCodePoints(current, start, -1)
                        else -> start
                    }
                    val to = when {
                        start != end -> end
                        usage == 76 && end < current.length -> Character.offsetByCodePoints(current, end, 1)
                        else -> end
                    }
                    val caret: Int
                    if (usage == 79 || usage == 80) {
                        caret = when {
                            start != end -> if (usage == 80) start else end
                            usage == 80 && start > 0 -> Character.offsetByCodePoints(current, start, -1)
                            usage == 79 && end < current.length -> Character.offsetByCodePoints(current, end, 1)
                            else -> start
                        }
                    } else {
                        val updated = current.replaceRange(from, to, text)
                        if (updated != current) {
                            val arguments = Bundle().apply {
                                putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, updated)
                            }
                            check(node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, arguments)) { "Android rejected remote text insertion" }
                        }
                        caret = from + text.length
                    }
                    val selection = Bundle().apply {
                        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret)
                        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret)
                    }
                    check(node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selection)) { "Android rejected the remote caret position" }
                } finally { node.recycle() }
            } finally { root.recycle() }
        }
    }

    /** Resolves the native window's coordinate space on Android versions with display metadata. */
    private fun displayIdOf(window: AccessibilityWindowInfo): Int =
        if (Build.VERSION.SDK_INT >= 30) window.displayId else Display.DEFAULT_DISPLAY

    /** Queries all displays on Android 11+, and the system window list on earlier releases. */
    private fun nativeWindows(): List<AccessibilityWindowInfo> {
        if (Build.VERSION.SDK_INT >= 30) {
            val displays = windowsOnAllDisplays
            return buildList { for (index in 0 until displays.size()) addAll(displays.valueAt(index)) }
        }
        return windows
    }

    /** Resolves exact IDs, the primary active window or a hosted display's top application. */
    private fun <T> withWindow(id: String?, displayId: Int, action: (AccessibilityWindowInfo) -> T): T {
        val entries = nativeWindows()
        try {
            val selected = when {
                id != null -> entries.singleOrNull { it.id.toString() == id }
                displayId == Display.DEFAULT_DISPLAY -> entries.singleOrNull { it.isActive && displayIdOf(it) == displayId }
                else -> entries.filter { it.type == AccessibilityWindowInfo.TYPE_APPLICATION && displayIdOf(it) == displayId }
                    .maxByOrNull { it.layer }
            } ?: error("UI_WINDOW_UNAVAILABLE: The selected Android window is unavailable or ambiguous; refresh list_windows")
            return action(selected)
        } finally { entries.forEach { it.recycle() } }
    }

    /** Formats every returned rectangle using the shared absolute-screen bounds grammar. */
    private fun bounds(rect: Rect): String = "[${rect.left},${rect.top}][${rect.right},${rect.bottom}]"

    /** Describes a native window without collecting its descendants. */
    private fun describeWindow(window: AccessibilityWindowInfo): JSONObject {
        val root = window.root
        try {
            val rect = Rect().also { window.getBoundsInScreen(it) }
            return JSONObject().put("windowId", window.id.toString()).put("title", window.title?.toString() ?: "")
                .put("packageName", root?.packageName?.toString() ?: "").put("bounds", bounds(rect))
                .put("displayId", displayIdOf(window))
                .put("isActive", window.isActive).put("isFocused", window.isFocused).put("isMinimized", false)
        } finally { root?.recycle() }
    }

    /** Preserves all exposed descendants, non-important views and native accessibility states. */
    private fun readNode(node: AccessibilityNodeInfo, origin: Rect): JSONObject {
        val rect = Rect().also { node.getBoundsInScreen(it) }
        rect.offset(-origin.left, -origin.top)
        val children = JSONArray()
        for (index in 0 until node.childCount) {
            val child = node.getChild(index) ?: continue
            try { children.put(readNode(child, origin)) } finally { child.recycle() }
        }
        return JSONObject().put("className", node.className?.toString() ?: JSONObject.NULL)
            .put("text", if (node.isPassword) JSONObject.NULL else node.text?.toString() ?: JSONObject.NULL)
            .put("contentDesc", if (node.isPassword) JSONObject.NULL else node.contentDescription?.toString() ?: JSONObject.NULL)
            .put("resourceId", node.viewIdResourceName ?: JSONObject.NULL).put("bounds", bounds(rect))
            .put("isClickable", node.isClickable).put("children", children)
            .put("properties", JSONObject().put("isEnabled", node.isEnabled).put("isFocused", node.isFocused)
                .put("isFocusable", node.isFocusable).put("isEditable", node.isEditable)
                .put("isVisible", node.isVisibleToUser).put("isScrollable", node.isScrollable)
                .put("isSelected", node.isSelected).put("isCheckable", node.isCheckable)
                .put("isChecked", node.isChecked).put("isPassword", node.isPassword)
                .put("actions", JSONArray(node.actionList.map { it.id })))
    }

    /** Uses local coordinates only for an explicitly selected native window. */
    private fun windowOrigin(window: AccessibilityWindowInfo, selected: Boolean): Rect =
        Rect().also { if (selected) window.getBoundsInScreen(it) }

    /** Captures the exact native display and crops only explicitly selected primary windows. */
    @Synchronized
    private fun captureSurface(displayId: Int, frame: Rect?, windowId: Int?, encoding: JSONObject? = null): JSONObject {
        check(Build.VERSION.SDK_INT >= 30) { "UI_UNSUPPORTED: Native display screenshots require Android 11 or later" }
        val wait = 350 - (SystemClock.uptimeMillis() - lastScreenshotAt)
        if (wait > 0) SystemClock.sleep(wait)
        lastScreenshotAt = SystemClock.uptimeMillis()
        val windowCapture = windowId != null && Build.VERSION.SDK_INT >= 34
        val finished = CountDownLatch(1)
        var bytes: ByteArray? = null
        var dimensions: JSONObject? = null
        var failure: Exception? = null
        val callback = object : TakeScreenshotCallback {
            /** Copies and closes the hardware buffer before publishing the PNG. */
            override fun onSuccess(result: ScreenshotResult) {
                try {
                    val hardware = try { checkNotNull(Bitmap.wrapHardwareBuffer(result.hardwareBuffer, result.colorSpace)) }
                        finally { result.hardwareBuffer.close() }
                    val image = try { checkNotNull(hardware.copy(Bitmap.Config.ARGB_8888, false)) }
                        finally { hardware.recycle() }
                    try {
                        val cropped = if (frame == null || windowCapture) image else Bitmap.createBitmap(image, frame.left, frame.top, frame.width(), frame.height())
                        try {
                            val output = ByteArrayOutputStream()
                            if (encoding == null) {
                                check(cropped.compress(Bitmap.CompressFormat.PNG, 100, output)) { "Android could not encode the selected screenshot" }
                            } else {
                                val width = minOf(cropped.width, encoding.getInt("max_width"))
                                val height = maxOf(1, cropped.height * width / cropped.width)
                                val scaled = Bitmap.createScaledBitmap(cropped, width, height, true)
                                try { check(scaled.compress(Bitmap.CompressFormat.JPEG, encoding.getInt("quality"), output)) { "Android could not encode the device frame" } }
                                finally { if (scaled !== cropped) scaled.recycle() }
                                dimensions = JSONObject().put("width", width).put("height", height).put("sourceWidth", cropped.width).put("sourceHeight", cropped.height)
                            }
                            bytes = output.toByteArray()
                        } finally { if (cropped !== image) cropped.recycle() }
                    } finally { image.recycle() }
                } catch (error: Exception) { failure = error }
                finally { finished.countDown() }
            }

            /** Preserves permission, secure-content and display capture failures. */
            override fun onFailure(errorCode: Int) {
                failure = IllegalStateException("Android rejected the selected display screenshot: $errorCode")
                finished.countDown()
            }
        }
        if (windowCapture) takeScreenshotOfWindow(checkNotNull(windowId), screenshotExecutor, callback)
        else takeScreenshot(displayId, screenshotExecutor, callback)
        check(finished.await(10, TimeUnit.SECONDS)) { "Android screenshot timed out" }
        failure?.let { throw it }
        val encoded = Base64.encodeToString(checkNotNull(bytes), Base64.NO_WRAP)
        return if (encoding == null) JSONObject().put("pngBase64", encoded) else checkNotNull(dimensions).put("jpegBase64", encoded)
    }

    private var surfaceStroke: GestureDescription.StrokeDescription? = null
    private var surfacePoint: Pair<Float, Float>? = null
    private var surfaceDisplay = Display.DEFAULT_DISPLAY

    /** Continues the same Android stroke so remote drags do not become independent swipes. */
    private fun surfacePointer(event: JSONObject, origin: Rect, displayId: Int) {
        check(Build.VERSION.SDK_INT >= 26) { "Continuous remote gestures require Android 8 or later" }
        val phase = event.getString("phase")
        if (phase == "move" && surfaceStroke == null) return
        require(event.getInt("button") == 0) { "Android touch input supports the primary button" }
        val point = event.getDouble("x").toFloat() + origin.left to event.getDouble("y").toFloat() + origin.top
        val previous = surfacePoint ?: point
        val path = Path().apply { moveTo(previous.first, previous.second); lineTo(point.first, point.second) }
        val ongoing = phase != "up"
        val stroke = if (phase == "down") {
            check(surfaceStroke == null) { "A remote touch is already pressed" }
            GestureDescription.StrokeDescription(path, 0, 16, true)
        } else checkNotNull(surfaceStroke) { "Remote touch ended before it started" }.continueStroke(path, 0, 16, ongoing)
        val builder = GestureDescription.Builder().addStroke(stroke)
        if (Build.VERSION.SDK_INT >= 30) builder.setDisplayId(displayId)
        val finished = CountDownLatch(1)
        var succeeded = false
        check(Handler(Looper.getMainLooper()).post {
            if (!dispatchGesture(builder.build(), object : GestureResultCallback() {
                /** Confirms delivery before the next continued stroke is submitted. */
                override fun onCompleted(gestureDescription: GestureDescription?) { succeeded = true; finished.countDown() }
                /** Cancels the stream instead of silently turning a drag into a tap. */
                override fun onCancelled(gestureDescription: GestureDescription?) { finished.countDown() }
            }, null)) finished.countDown()
        }) { "Android's input thread is unavailable" }
        check(finished.await(5, TimeUnit.SECONDS) && succeeded) { "UI_INPUT_REJECTED: Android rejected or cancelled remote touch input" }
        surfaceStroke = if (ongoing) stroke else null
        surfacePoint = if (ongoing) point else null
        surfaceDisplay = displayId
    }

    /** Finishes only the touch stroke owned by the current remote input stream. */
    private fun releaseSurfaceInput() {
        val point = surfacePoint ?: return
        surfacePointer(JSONObject().put("x", point.first).put("y", point.second).put("phase", "up").put("button", 0), Rect(), surfaceDisplay)
    }

    /** Requests input focus from a focusable descendant without generating touch input. */
    private fun focusInput(node: AccessibilityNodeInfo): Boolean {
        if (node.isFocusable && node.performAction(AccessibilityNodeInfo.ACTION_FOCUS)) return true
        for (index in 0 until node.childCount) {
            val child = node.getChild(index) ?: continue
            try { if (focusInput(child)) return true } finally { child.recycle() }
        }
        return false
    }

    /** Focuses a selected native window and verifies the resulting window focus. */
    private fun focusWindow(id: String?, displayId: Int) {
        if (id == null) awaitDisplayWindow(displayId)
        withWindow(id, displayId) { window ->
            if (!window.isFocused) {
                val root = window.root ?: error("UI_NOT_READY: The selected Android window has no accessible root")
                try { check(focusInput(root)) { "Android rejected input focus for the selected window" } }
                finally { root.recycle() }
            }
        }
        val deadline = SystemClock.uptimeMillis() + 2000
        while (!withWindow(id, displayId) { it.isFocused }) {
            check(SystemClock.uptimeMillis() < deadline) { "UI_FOCUS_REQUIRED: The selected Android window did not gain input focus" }
            SystemClock.sleep(20)
        }
    }

    /** Waits for the same display's application after its Surface has been restored. */
    private fun awaitDisplayWindow(displayId: Int) {
        val deadline = SystemClock.uptimeMillis() + 5000
        while (true) {
            val entries = nativeWindows()
            val available = try { entries.any { it.type == AccessibilityWindowInfo.TYPE_APPLICATION && displayIdOf(it) == displayId } }
                finally { entries.forEach { it.recycle() } }
            if (available) return
            check(SystemClock.uptimeMillis() < deadline) { "UI_NOT_READY: The selected Android display did not expose an application window" }
            SystemClock.sleep(20)
        }
    }

    /** Collects exact editable matches throughout the native window. */
    private fun findInputs(node: AccessibilityNodeInfo, resourceId: String?, result: MutableList<AccessibilityNodeInfo>) {
        val matches = if (resourceId == null) node.isFocused else node.viewIdResourceName == resourceId
        if (node.isEditable && matches) result.add(AccessibilityNodeInfo.obtain(node))
        for (index in 0 until node.childCount) {
            val child = node.getChild(index) ?: continue
            try { findInputs(child, resourceId, result) } finally { child.recycle() }
        }
    }

    /** Waits for gesture completion and reports rejection, cancellation or timeout. */
    private fun performGesture(path: Path, duration: Long, displayId: Int) {
        val finished = CountDownLatch(1)
        var completed = false
        var accepted = false
        val builder = GestureDescription.Builder().addStroke(GestureDescription.StrokeDescription(path, 0, duration))
        if (Build.VERSION.SDK_INT >= 30) builder.setDisplayId(displayId)
        val gesture = builder.build()
        check(Handler(Looper.getMainLooper()).post {
            accepted = dispatchGesture(gesture, object : GestureResultCallback() {
                /** Publishes successful completion to the operation worker. */
                override fun onCompleted(gestureDescription: GestureDescription?) { completed = true; finished.countDown() }
                /** Publishes cancellation without reporting success. */
                override fun onCancelled(gestureDescription: GestureDescription?) { finished.countDown() }
            }, null)
            if (!accepted) finished.countDown()
        }) { "Android's input thread is unavailable" }
        check(finished.await(duration + 5000, TimeUnit.MILLISECONDS)) { "Android gesture completion timed out" }
        check(accepted) { "Android rejected the gesture" }
        check(completed) { "Android cancelled the gesture" }
    }
}
