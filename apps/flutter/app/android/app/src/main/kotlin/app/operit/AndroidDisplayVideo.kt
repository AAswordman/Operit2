package app.operit

import android.content.Context
import android.graphics.Rect
import app.operit.core.tools.system.ProjectionGpuSurface
import app.operit.core.tools.system.ProjectionVideoEncoder
import org.json.JSONObject

/** Streams one shell-authorized display or window crop through the existing hardware encoder. */
internal class AndroidDisplayVideo(context: Context, private val server: AndroidUiServer,
    private val window: JSONObject, config: JSONObject) {
    private val windowId = window.getString("windowId")
    private val width = window.getInt("sourceWidth")
    private val height = window.getInt("sourceHeight")
    private val shellVideo = window.optBoolean("shellVideo", false)
    private val gpu = ProjectionGpuSurface(width, height)
    private val encoder: ProjectionVideoEncoder
    val id: String get() = encoder.id
    @Volatile var active = true
        private set

    /** Shares native compositor output with the hardware encoder through a separate GPU consumer. */
    init {
        try {
            server.attachVideoSurface(windowId, gpu.surface)
            val bounds = if (shellVideo) Rect(window.getInt("left"), window.getInt("top"),
                window.getInt("left") + window.getInt("width"), window.getInt("top") + window.getInt("height"))
                else Rect(0, 0, width, height)
            encoder = ProjectionVideoEncoder(context, gpu, bounds, config) { close() }
        } catch (error: Throwable) {
            try { server.detachVideoSurface(windowId) }
            catch (cleanup: Throwable) { error.addSuppressed(cleanup) }
            finally { gpu.close() }
            throw error
        }
    }

    /** Exposes the exact source display coordinates used by native accessibility input. */
    fun description(): JSONObject = encoder.description()

    /** Rejects stale IDs rather than attaching feedback to a new source window. */
    fun next(id: String): JSONObject {
        check(active && id == encoder.id) { "This native display video session has ended" }
        if (shellVideo) server.checkVideo(windowId)
        else check(server.windows().let { windows -> (0 until windows.length()).any { windows.getJSONObject(it).getString("windowId") == windowId } }) {
            "The captured native Android window has closed"
        }
        return encoder.next()
    }

    /** Updates the exact native display encoder without waiting on its output condition. */
    fun update(id: String, feedback: JSONObject) {
        check(active && id == encoder.id) { "This native display video session has ended" }
        encoder.update(feedback)
    }

    /** Stops only video resources, preserving the application's native display and UI. */
    fun close() {
        synchronized(this) { if (!active) return; active = false }
        try { encoder.close() }
        finally { try { server.detachVideoSurface(windowId) } finally { gpu.close() } }
    }
}
