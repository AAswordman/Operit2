package app.operit.core.tools.system

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Rect
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.os.Handler
import android.os.Looper
import android.util.DisplayMetrics
import android.view.WindowManager
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream

/** Owns one projection authorization and its shared GPU capture source for AI and remote video. */
class MediaProjectionCaptureManager(private val context: Context, private val mediaProjection: MediaProjection,
    private val onProjectionEnded: () -> Unit = {}) {
    private var virtualDisplay: VirtualDisplay? = null
    private var gpu: ProjectionGpuSurface? = null
    private var video: ProjectionVideoEncoder? = null
    private var callback: MediaProjection.Callback? = null
    private var width = 0
    private var height = 0
    private var stopped = false
    private var capturing = false

    /** Creates exactly one virtual display for the lifetime of this projection grant. */
    @Synchronized fun setupDisplay() {
        check(!stopped) { "Screen recording authorization has ended" }
        if (virtualDisplay != null) { setCapturing(true); return }
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        (context.getSystemService(Context.WINDOW_SERVICE) as WindowManager).defaultDisplay.getRealMetrics(metrics)
        width = metrics.widthPixels; height = metrics.heightPixels
        val listener = object : MediaProjection.Callback() {
            /** Releases every consumer when the user or Android stops screen sharing. */
            override fun onStop() { release(); onProjectionEnded() }

            /** Requires renegotiation rather than sending rotated frames with stale input geometry. */
            override fun onCapturedContentResize(newWidth: Int, newHeight: Int) {
                resize(newWidth, newHeight)
            }
        }
        callback = listener
        mediaProjection.registerCallback(listener, Handler(Looper.getMainLooper()))
        val source = ProjectionGpuSurface(width, height)
        try {
            virtualDisplay = mediaProjection.createVirtualDisplay("OperitScreenCapture", width, height, metrics.densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, source.surface, null, null)
            gpu = source; capturing = true
        } catch (error: Throwable) {
            source.close(); mediaProjection.unregisterCallback(listener); callback = null; stopped = true
            throw error
        }
    }

    /** Reuses the authorized virtual display after rotation and ends streams with stale input geometry. */
    @Synchronized private fun resize(newWidth: Int, newHeight: Int) {
        if (stopped || (newWidth == width && newHeight == height)) return
        check(newWidth > 0 && newHeight > 0) { "Projection returned invalid content dimensions" }
        video?.close()
        val display = checkNotNull(virtualDisplay)
        val source = ProjectionGpuSurface(newWidth, newHeight)
        try {
            display.surface = null
            display.resize(newWidth, newHeight, context.resources.displayMetrics.densityDpi)
            gpu?.close(); gpu = source; width = newWidth; height = newHeight
            display.surface = source.surface; capturing = true
            if (video == null) setCapturing(false)
        } catch (error: Throwable) { source.close(); throw error }
    }

    /** Starts one hardware video consumer on the shared source without interrupting AI snapshots. */
    @Synchronized fun openVideo(bounds: Rect?, config: JSONObject): JSONObject {
        setupDisplay()
        check(video == null) { "Another page already streams this projection" }
        val encoder = ProjectionVideoEncoder(context, checkNotNull(gpu), bounds ?: Rect(0, 0, width, height), config, ::videoClosed)
        video = encoder
        return encoder.description()
    }

    /** Reads the exact live session while retaining native capture outside route round trips. */
    fun nextVideo(id: String): JSONObject {
        val encoder = synchronized(this) { checkNotNull(video) { "Video session has ended" } }
        check(encoder.id == id) { "Unknown video session" }
        return encoder.next()
    }

    /** Applies independent controls without holding the manager during output waits. */
    fun updateVideo(id: String, feedback: JSONObject) {
        val encoder = synchronized(this) { checkNotNull(video) { "Video session has ended" } }
        check(encoder.id == id) { "Unknown video session" }
        encoder.update(feedback)
    }

    /** Stops only the requesting video's encoder while retaining the projection for AI snapshots. */
    @Synchronized fun closeVideo(id: String) {
        val encoder = video ?: return
        check(encoder.id == id) { "Unknown video session" }
        encoder.close()
    }

    /** Exposes lease ownership so a new explicit viewer can replace an expired session. */
    @Synchronized fun hasActiveVideo(): Boolean = video != null

    /** Parks projection composition when its last continuous consumer has released the encoder. */
    @Synchronized private fun videoClosed(id: String) {
        if (video?.id != id) return
        video = null; setCapturing(false)
    }

    /** Resumes or parks the existing virtual display without consuming another projection grant. */
    private fun setCapturing(active: Boolean) {
        if (capturing == active) return
        virtualDisplay?.surface = if (active) checkNotNull(gpu).surface else null
        capturing = active
    }

    /** Reads back pixels only when AI explicitly asks for a screenshot. */
    @Synchronized fun captureToBitmap(): Bitmap? {
        return try { gpu?.snapshot() }
        finally { if (video == null) setCapturing(false) }
    }

    /** Encodes one requested screenshot independently from continuous video delivery. */
    fun captureToFile(file: File): Boolean {
        val bitmap = captureToBitmap() ?: return false
        return try { FileOutputStream(file).use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) } }
        finally { bitmap.recycle() }
    }

    /** Releases the one-shot projection owner and all native consumers deterministically. */
    @Synchronized fun release() {
        if (stopped) return
        stopped = true
        try { video?.close() }
        finally {
            video = null
            try { virtualDisplay?.release() }
            finally {
                virtualDisplay = null
                try { gpu?.close() }
                finally {
                    gpu = null
                    callback?.let { mediaProjection.unregisterCallback(it) }; callback = null
                }
            }
        }
    }
}
