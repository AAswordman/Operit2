package app.operit.core.tools.system

import android.content.Context
import android.graphics.Color
import android.graphics.Rect
import android.media.MediaCodec
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import org.json.JSONObject
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

/** Exercises production codec shutdown in a shell process without installing or replacing an app. */
object VideoEncoderLifecycleSmoke {
    /** Prints complete failure diagnostics before Android terminates the shell test process. */
    @JvmStatic fun main(arguments: Array<String>) {
        try { runChecks() }
        catch (failure: Throwable) { failure.printStackTrace(); kotlin.system.exitProcess(1) }
    }

    /** Obtains Android services and checks queued callbacks plus live feedback/shutdown races. */
    private fun runChecks() {
        Looper.prepareMainLooper()
        val activityThread = Class.forName("android.app.ActivityThread")
        val owner = activityThread.getMethod("systemMain").invoke(null)
        val context = activityThread.getMethod("getSystemContext").invoke(owner) as Context
        val gpu = ProjectionGpuSurface(640, 480)
        try {
            queuedCallbacks(context, gpu)
            repeat(12) { liveShutdown(context, gpu, it % 2 == 0) }
            println("VIDEO_LIFECYCLE_PASSED: queued empty/data callbacks; 12 live update/close races (external and callback-owner close)")
        } finally { gpu.close() }
    }

    /** Delivers stale callbacks on their actual owner after stop/release invalidates buffer indices. */
    private fun queuedCallbacks(context: Context, gpu: ProjectionGpuSurface) {
        val closes = AtomicInteger()
        val encoder = encoder(context, gpu, closes)
        val codec = field(encoder, "codec") as MediaCodec
        val callback = MediaCodec::class.java.getDeclaredField("mCallback").apply { isAccessible = true }
            .get(codec) as MediaCodec.Callback
        val thread = field(encoder, "thread") as HandlerThread
        val errors = AtomicReference<Throwable>()
        thread.uncaughtExceptionHandler = Thread.UncaughtExceptionHandler { _, error -> errors.set(error) }
        val entered = CountDownLatch(1)
        val resume = CountDownLatch(1)
        val delivered = CountDownLatch(1)
        val handler = Handler(thread.looper)
        check(handler.post { entered.countDown(); check(resume.await(10, TimeUnit.SECONDS)) })
        check(entered.await(5, TimeUnit.SECONDS))
        check(handler.post {
            try {
                callback.onOutputBufferAvailable(codec, 0, MediaCodec.BufferInfo())
                callback.onOutputBufferAvailable(codec, 0, MediaCodec.BufferInfo().apply { size = 32 })
            } finally { delivered.countDown() }
        })
        try { encoder.close(); encoder.close() }
        finally { resume.countDown() }
        check(delivered.await(5, TimeUnit.SECONDS)) { "Queued callbacks were not delivered" }
        thread.join(5000)
        check(!thread.isAlive) { "Codec callback thread did not stop" }
        errors.get()?.let { throw AssertionError("A stale callback touched the stopped codec", it) }
        check(closes.get() == 1) { "Shutdown notified its owner more than once" }
        check(field(encoder, "failure") == null) { "A stale callback recorded a codec failure" }
    }

    /** Produces real encoded frames before racing key-frame/bitrate feedback with external close. */
    private fun liveShutdown(context: Context, gpu: ProjectionGpuSurface, closeOnOwner: Boolean) {
        val closes = AtomicInteger()
        val encoder = encoder(context, gpu, closes)
        val thread = field(encoder, "thread") as HandlerThread
        val errors = AtomicReference<Throwable>()
        thread.uncaughtExceptionHandler = Thread.UncaughtExceptionHandler { _, error -> errors.set(error) }
        val feedbackStarted = CountDownLatch(1)
        val feedback = FutureTask {
            feedbackStarted.countDown()
            try {
                repeat(20) {
                    encoder.update(JSONObject().put("fps", 30).put("bitrateKbps", 800 + it * 10)
                        .put("requestKeyFrame", true).put("discardPending", false).put("paused", false))
                }
            } catch (ended: IllegalStateException) {
                check(ended.message == "Video session has ended") { "Unexpected feedback failure: $ended" }
            }
        }
        try {
            encoder.update(JSONObject().put("fps", 30).put("bitrateKbps", 1000)
                .put("requestKeyFrame", true).put("discardPending", false).put("paused", false))
            val canvas = gpu.surface.lockCanvas(null)
            try { canvas.drawColor(Color.BLUE) }
            finally { gpu.surface.unlockCanvasAndPost(canvas) }
            val read = FutureTask { encoder.next() }
            Thread(read, "VideoLifecycleRead").start()
            check(java.nio.ByteBuffer.wrap(read.get(5, TimeUnit.SECONDS)).order(java.nio.ByteOrder.LITTLE_ENDIAN).getInt(32) == 1) { "No hardware output" }
            Thread(feedback, "VideoLifecycleFeedback").start()
            check(feedbackStarted.await(5, TimeUnit.SECONDS))
            if (closeOnOwner) {
                val close = FutureTask { encoder.close() }
                check(Handler(thread.looper).post(close))
                close.get(5, TimeUnit.SECONDS)
            } else encoder.close()
            feedback.get(5, TimeUnit.SECONDS)
            thread.join(5000)
            check(!thread.isAlive)
            errors.get()?.let { throw AssertionError("Codec callback crashed during shutdown", it) }
            check(field(encoder, "failure") == null) { "Live shutdown recorded a codec failure" }
            check(closes.get() == 1)
        } finally { encoder.close() }
    }

    /** Creates a production hardware encoder with a counted owner notification. */
    private fun encoder(context: Context, gpu: ProjectionGpuSurface, closes: AtomicInteger) =
        ProjectionVideoEncoder(context, gpu, Rect(0, 0, 640, 480),
            JSONObject().put("maxWidth", 640).put("fps", 30).put("bitrateKbps", 1000)) { closes.incrementAndGet() }

    /** Reads production ownership fields only to control callback ordering and inspect test outcomes. */
    private fun field(encoder: ProjectionVideoEncoder, name: String): Any? =
        ProjectionVideoEncoder::class.java.getDeclaredField(name).apply { isAccessible = true }.get(encoder)
}
