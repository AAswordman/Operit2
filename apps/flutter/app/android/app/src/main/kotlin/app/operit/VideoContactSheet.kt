package app.operit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.media.MediaMetadataRetriever
import android.os.Build
import java.io.ByteArrayOutputStream
import java.util.Locale
import kotlin.math.min
import kotlin.math.roundToInt

/** Bounded preview for image-only endpoints. Times are sample targets, not frame PTS. */
internal object VideoContactSheet {
    private const val WIDTH = 448
    private const val HEIGHT = 336
    private const val LABEL = 40

    fun times(durationMs: Long): List<Long> {
        require(durationMs in 1..Long.MAX_VALUE / 1000)
        val count = min(12L, 1 + (durationMs - 1) / 1000).toInt()
        return List(count) { i -> durationMs * (2 * i + 1) / (2 * count) }
    }

    /** Caller owns the descriptor. No video bytes or audio leave the device here. */
    fun render(descriptor: java.io.FileDescriptor): ByteArray {
        require(Build.VERSION.SDK_INT >= 27)
        val reader = MediaMetadataRetriever()
        try {
            reader.setDataSource(descriptor)
            val samples = times(requireNotNull(
                reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
            ))
            val cols = min(3, samples.size)
            val rows = (samples.size + cols - 1) / cols
            val result = Bitmap.createBitmap(cols * WIDTH, rows * (HEIGHT + LABEL), Bitmap.Config.ARGB_8888)
            try {
                val canvas = Canvas(result)
                canvas.drawColor(Color.BLACK)
                val brush = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply {
                    color = Color.WHITE
                    textSize = 26f
                }
                samples.forEachIndexed { index, ms ->
                    val frame = requireNotNull(reader.getScaledFrameAtTime(
                        ms * 1000, MediaMetadataRetriever.OPTION_CLOSEST, WIDTH, HEIGHT
                    )) { "Cannot decode video frame" }
                    try {
                        val left = index % cols * WIDTH
                        val top = index / cols * (HEIGHT + LABEL)
                        val scale = min(WIDTH.toDouble() / frame.width, HEIGHT.toDouble() / frame.height)
                        val w = (frame.width * scale).roundToInt().coerceAtLeast(1)
                        val h = (frame.height * scale).roundToInt().coerceAtLeast(1)
                        val x = left + (WIDTH - w) / 2
                        val y = top + (HEIGHT - h) / 2
                        canvas.drawBitmap(frame, null, Rect(x, y, x + w, y + h), brush)
                        val label = String.format(Locale.ROOT, "~%02d:%02d.%03d", ms / 60000, ms / 1000 % 60, ms % 1000)
                        canvas.drawText(label, left + 14f, top + HEIGHT + 29f, brush)
                    } finally {
                        frame.recycle()
                    }
                }
                return ByteArrayOutputStream().use { output ->
                    check(result.compress(Bitmap.CompressFormat.JPEG, 88, output))
                    output.toByteArray()
                }
            } finally {
                result.recycle()
            }
        } finally {
            reader.release()
        }
    }
}
