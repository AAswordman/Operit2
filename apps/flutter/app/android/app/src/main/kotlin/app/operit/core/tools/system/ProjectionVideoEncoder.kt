package app.operit.core.tools.system

import android.content.Context
import android.graphics.Rect
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.PowerManager
import android.os.SystemClock
import android.view.Surface
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.ArrayDeque
import java.util.UUID

/** Encodes the projection GPU surface with a verified hardware AVC Surface encoder. */
internal class ProjectionVideoEncoder(
    context: Context,
    private val gpu: ProjectionGpuSurface,
    val bounds: Rect,
    config: JSONObject,
    sdkInt: Int,
    private val onClosed: (String) -> Unit,
) {
    constructor(
        context: Context, gpu: ProjectionGpuSurface, bounds: Rect, config: JSONObject, onClosed: (String) -> Unit,
    ) : this(context, gpu, bounds, config, android.os.Build.VERSION.SDK_INT, onClosed)

    val id = UUID.randomUUID().toString()
    private val power = context.getSystemService(PowerManager::class.java)
    private val thread = HandlerThread("OperitHardwareVideo")
    private val codecLock = Any()
    private val lock = Object()
    private data class Packet(val data: ByteArray, val pts: Long, val sequence: Long, val key: Boolean, val queuedAt: Long = SystemClock.uptimeMillis())
    private val packets = ArrayDeque<Packet>()
    private val width = minOf(bounds.width(), config.getInt("maxWidth")) and -2
    private val height = maxOf(2, (bounds.height().toLong() * width / bounds.width()).toInt() and -2)
    private var fps = config.getInt("fps")
    private var bitrate = config.getInt("bitrateKbps")
    private val fallbackFpsLimit: Int?
    private val codec: MediaCodec
    private val input: Surface
    private var sequence = 0L
    private var epoch = 1L
    private var queuedBytes = 0
    private var paused = true
    private var pending = 0
    private var waitingForKey = true
    private var parameters = ByteArray(0)
    private var originPts: Long? = null
    private var failure: String? = null
    private var codecRunning = false
    @Volatile private var closed = false
    @Volatile private var lastRead = SystemClock.uptimeMillis()

    /** Selects codec capabilities before allocation and never enables a software encoder. */
    init {
        check(sdkInt >= 29) { "Hardware video requires Android 10 or later" }
        require(fps in 1..120) { "Video FPS must be 1..120" }
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate * 1000)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2)
            setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_VBR)
        }
        val hardware = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { info ->
            info.isEncoder && info.isHardwareAccelerated && info.supportedTypes.any { it == MediaFormat.MIMETYPE_VIDEO_AVC }
        }
        val capabilities = mutableMapOf<MediaCodecInfo, MediaCodecInfo.CodecCapabilities>()
        // Prefer the original full format on any hardware encoder before lowering FPS.
        // Check every resulting format, not just a codec's global FPS range.
        val requestedFps = fps
        val (selected, selectedFps) = (requestedFps downTo 1).firstNotNullOfOrNull { rate ->
            format.setInteger(MediaFormat.KEY_FRAME_RATE, rate)
            hardware.firstOrNull { info ->
                capabilities.getOrPut(info) { info.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC) }
                    .isFormatSupported(format)
            }?.let { it to rate }
        } ?: error("No hardware AVC Surface encoder supports the selected dimensions and frame rate")
        fps = selectedFps
        fallbackFpsLimit = selectedFps.takeIf { it < requestedFps }
        codec = MediaCodec.createByCodecName(selected.name)
        try {
            // Failed negotiation or codec creation must not leave a running callback thread.
            thread.start()
            codec.setCallback(object : MediaCodec.Callback() {
                /** Surface-input encoders never request ByteBuffer input. */
                override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit

                /** Copies compressed access units only and immediately releases the codec buffer. */
                override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) = synchronized(codecLock) {
                    // stop() invalidates queued buffer indices; only running callbacks own buffers.
                    if (!codecRunning) return
                    try {
                        try {
                            if (info.size == 0) return
                            val buffer = checkNotNull(codec.getOutputBuffer(index))
                            buffer.position(info.offset); buffer.limit(info.offset + info.size)
                            val bytes = ByteArray(info.size); buffer.get(bytes)
                            synchronized(lock) {
                                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) { parameters = bytes; return@synchronized }
                                pending--
                                val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                                if (packets.size >= 3 || queuedBytes + bytes.size > 8 * 1024 * 1024) {
                                    packets.clear(); queuedBytes = 0; waitingForKey = true; epoch++
                                    requestKeyFrame()
                                }
                                if (waitingForKey && !key) return@synchronized
                                waitingForKey = false
                                val data = if (key) parameters + bytes else bytes
                                if (originPts == null) originPts = info.presentationTimeUs
                                packets.add(Packet(data, info.presentationTimeUs - originPts!!, ++sequence, key))
                                queuedBytes += data.size; lock.notifyAll()
                            }
                        } finally { codec.releaseOutputBuffer(index, false) }
                    } catch (error: Exception) { synchronized(lock) { failure = error.toString(); lock.notifyAll() } }
                }

                /** Retains SPS/PPS for independently decodable key frames after congestion resets. */
                override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {
                    synchronized(lock) {
                        parameters = listOf("csd-0", "csd-1").filter { format.containsKey(it) }.flatMap { key ->
                            val buffer = checkNotNull(format.getByteBuffer(key)).duplicate()
                            val bytes = ByteArray(buffer.remaining()); buffer.get(bytes); bytes.toList()
                        }.toByteArray()
                    }
                }

                /** Ends the session on native encoder failures rather than restarting silently. */
                override fun onError(codec: MediaCodec, error: MediaCodec.CodecException) {
                    synchronized(lock) { failure = error.diagnosticInfo; lock.notifyAll() }
                }
            }, Handler(thread.looper))
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            input = codec.createInputSurface()
            gpu.attach(input, width, height, bounds, fps) {
                synchronized(lock) {
                    if (paused || packets.size + pending >= 3) false
                    else { pending++; true }
                }
            }
            synchronized(codecLock) {
                codec.start()
                codecRunning = true
            }
            val handler = Handler(thread.looper)
            val lease = object : Runnable {
                /** Stops abandoned capture without retaining a phone encoder after disconnect. */
                override fun run() {
                    if (closed) return
                    if (SystemClock.uptimeMillis() - lastRead > 15_000) close()
                    else handler.postDelayed(this, 1000)
                }
            }
            handler.postDelayed(lease, 1000)
        } catch (error: Throwable) {
            synchronized(codecLock) { closed = true; codecRunning = false }
            try { codec.release() } finally { thread.quitSafely() }
            throw error
        }
    }

    /** Reports the negotiated native codec and source coordinate space. */
    fun description(): JSONObject = JSONObject().put("sessionId", id).put("codec", "h264").put("encoder", codec.name).put("cursorMode", "embedded")
        .put("width", width).put("height", height).put("sourceWidth", bounds.width()).put("sourceHeight", bounds.height())

    /** Requests an IDR frame through the running hardware codec. */
    private fun requestKeyFrame() = codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })

    /** Applies independent frame pacing, bitrate and key-frame feedback. */
    fun update(feedback: JSONObject) {
        check(!closed) { "Video session has ended" }; lastRead = SystemClock.uptimeMillis()
        synchronized(lock) { paused = feedback.getBoolean("paused") }
        val requestedRate = feedback.getInt("fps")
        // A downgraded session must not immediately return to the rejected FPS
        // on the viewer's next feedback. Ordinary sessions retain existing pacing.
        val rate = fallbackFpsLimit?.let { minOf(requestedRate, it) } ?: requestedRate
        val budget = feedback.getInt("bitrateKbps")
        // GPU submission may need output buffers to drain, so never wait for it under codecLock.
        gpu.setFrameRate(rate)
        synchronized(codecLock) {
            check(!closed) { "Video session has ended" }; fps = rate
            if (budget != bitrate) {
                codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, budget * 1000) }); bitrate = budget
            }
            if (feedback.getBoolean("discardPending")) synchronized(lock) {
                packets.clear(); queuedBytes = 0; epoch++; waitingForKey = true
            }
            if (feedback.getBoolean("requestKeyFrame")) requestKeyFrame()
        }
    }

    /** Moves one binary access unit out of the codec lock before owner-bridge serialization. */
    fun next(): ByteArray {
        var expired = false
        val (packet, batchEpoch) = synchronized(lock) {
            val deadline = SystemClock.uptimeMillis() + 30_000
            while (packets.isEmpty() && failure == null && !closed) {
                val remaining = deadline - SystemClock.uptimeMillis()
                if (remaining <= 0) break
                lock.wait(remaining)
            }
            check(!closed) { "Video session has ended" }
            failure?.let { error(it) }
            if (packets.isNotEmpty() && SystemClock.uptimeMillis() - packets.first().queuedAt > 200) {
                packets.clear(); queuedBytes = 0; epoch++; waitingForKey = true; expired = true
            }
            val packet = packets.pollFirst()
            if (packet != null) queuedBytes -= packet.data.size
            Pair(packet, epoch)
        }
        if (expired) synchronized(codecLock) { if (!closed) requestKeyFrame() }
        val payloadSize = 24 + if (packet == null) 0 else 24 + packet.data.size
        return ByteBuffer.allocate(12 + payloadSize).order(ByteOrder.LITTLE_ENDIAN).apply {
            put(byteArrayOf(0x4f, 0x44, 0x56, 0x32)); putInt(1); putInt(payloadSize)
            putInt(bounds.width()); putInt(bounds.height()); putLong(batchEpoch)
            putInt(power.currentThermalStatus); putInt(if (packet == null) 0 else 1)
            if (packet != null) {
                putLong(packet.sequence); putLong(packet.pts)
                putInt(if (packet.key) 1 else 0); putInt(packet.data.size); put(packet.data)
            }
        }.array()
    }

    /** Detaches GPU output before releasing codec surfaces and callback ownership. */
    fun close() {
        synchronized(codecLock) {
            if (closed) return
            closed = true
        }
        try { gpu.detach() }
        finally {
            // Keep draining output until GPU detachment completes, then invalidate queued callbacks.
            synchronized(codecLock) { codecRunning = false }
            try { codec.stop() }
            finally {
                try { codec.release() }
                finally {
                    input.release(); thread.quitSafely()
                    synchronized(lock) { packets.clear(); lock.notifyAll() }
                    onClosed(id)
                }
            }
        }
    }
}
