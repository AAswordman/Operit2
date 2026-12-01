package app.operit.core.tools.system

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.BroadcastReceiver
import android.content.IntentFilter
import android.graphics.Rect
import android.graphics.Color
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.media.projection.MediaProjectionManager
import android.os.Bundle
import android.os.Binder
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.ProgressBar
import org.json.JSONObject
import org.json.JSONArray
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import app.operit.windowserver.IUiServer

/** Exercises production projection/GPU/codec classes without rebuilding or replacing the user's app. */
class VideoSmokeActivity : Activity(), SurfaceHolder.Callback {
    companion object { @Volatile var output: Surface? = null }
    private lateinit var status: TextView
    private lateinit var progress: ProgressBar
    private var ticks = 0
    private val handler = Handler(Looper.getMainLooper())
    private val owner = Binder()
    private var mirrorReceiver: BroadcastReceiver? = null
    private val animation = object : Runnable {
        /** Moves a normal progress indicator on a fixed background without flashing colors. */
        override fun run() {
            ++ticks
            if (ticks % 20 == 1) status.text = "Operit hardware video test\nVideo connection active · ${ticks / 20}s"
            progress.progress = ticks % 200
            handler.postDelayed(this, 50)
        }
    }

    /** Displays the hardware decoder Surface and an animated capture source. */
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        status = TextView(this).apply { textSize = 24f; setTextColor(Color.BLACK); setPadding(24, 50, 24, 20) }
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply { max = 200 }
        val surface = SurfaceView(this).apply { holder.addCallback(this@VideoSmokeActivity) }
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.rgb(240, 242, 245))
            addView(status, LinearLayout.LayoutParams(-1, 240))
            addView(progress, LinearLayout.LayoutParams(-1, 16))
            addView(surface, LinearLayout.LayoutParams(-1, 0, 1f))
        }
        setContentView(layout); handler.post(animation)
    }

    /** Starts the selected decoder test only after Android creates its real rendering Surface. */
    override fun surfaceCreated(holder: SurfaceHolder) {
        output = holder.surface
        if (intent.getStringExtra("mode") == "decode") Thread { VideoSmoke.runDecode(this) }.start()
        else if (intent.getStringExtra("mode") == "mirror") {
            val receiver = object : BroadcastReceiver() {
                /** Attaches the test owner's window session to the production shell payload. */
                override fun onReceive(context: Context, intent: Intent) {
                    if (intent.getStringExtra("nonce") != "video-smoke") return
                    val server = IUiServer.Stub.asInterface(intent.getBundleExtra("endpoint")!!.getBinder("server"))
                    Thread {
                        try {
                            check(server.protocolVersion == 4)
                            val session = Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowSession").invoke(null) as android.os.IInterface
                            server.attach(owner, session.asBinder())
                            VideoSmoke.runMirror(this@VideoSmokeActivity, server)
                        } catch (failure: Throwable) { VideoSmoke.report(this@VideoSmokeActivity, JSONObject().put("error", android.util.Log.getStackTraceString(failure))) }
                        finally { server.execute(JSONObject().put("operation", "shutdown").toString()) }
                    }.start()
                }
            }
            mirrorReceiver = receiver
            registerReceiver(receiver, IntentFilter(packageName + ".UI_SERVER_READY"), android.Manifest.permission.DUMP, null, Context.RECEIVER_EXPORTED)
            File(filesDir, "mirror-ready").writeText("ready")
        }
        else {
            val manager = getSystemService(MediaProjectionManager::class.java)
            startActivityForResult(manager.createScreenCaptureIntent(), 7)
        }
    }

    /** Keeps decoder output attached to the same native Surface throughout layout changes. */
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) { output = holder.surface }

    /** Removes a destroyed presentation target from the test owner. */
    override fun surfaceDestroyed(holder: SurfaceHolder) { output = null }

    /** Transfers only an explicitly granted projection token into its required foreground service. */
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != 7) return
        if (resultCode != RESULT_OK || data == null) { VideoSmoke.report(this, JSONObject().put("error", "Screen capture grant was denied")); return }
        startForegroundService(Intent(this, VideoSmokeService::class.java).putExtra("grant", data).putExtra("code", resultCode))
    }

    /** Stops test animation when leaving the controlled fixture. */
    override fun onDestroy() { handler.removeCallbacks(animation); mirrorReceiver?.let { unregisterReceiver(it) }; super.onDestroy() }
}

/** Provides controlled changing content on the exact virtual display under test. */
class MirrorSourceActivity : Activity() {
    private val handler = Handler(Looper.getMainLooper())
    private lateinit var text: TextView
    private lateinit var progress: ProgressBar
    private var frame = 0
    private val update = object : Runnable {
        /** Updates an ordinary progress bar while keeping the background and text stable. */
        override fun run() {
            ++frame
            progress.progress = frame % 200
            handler.postDelayed(this, 50)
        }
    }
    /** Creates a standalone animated native window for compositor capture. */
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        text = TextView(this).apply {
            textSize = 26f; setTextColor(Color.DKGRAY); setPadding(24, 48, 24, 24)
            text = "Operit window video\nConnected to this device"
        }
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply { max = 200 }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL; setBackgroundColor(Color.rgb(240, 242, 245))
            addView(text, LinearLayout.LayoutParams(-1, -2))
            addView(progress, LinearLayout.LayoutParams(-1, 16))
        }); handler.post(update)
    }
    /** Removes source animation when the native task is closed. */
    override fun onDestroy() { handler.removeCallbacks(update); super.onDestroy() }
}

/** Holds the Android-required visible recording lifetime while exercising production capture code. */
class VideoSmokeService : Service() {
    /** Publishes a foreground recording notification before consuming the one-shot grant. */
    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel("video", "Hardware video test", NotificationManager.IMPORTANCE_LOW))
        startForeground(1, Notification.Builder(this, "video").setSmallIcon(android.R.drawable.ic_menu_camera)
            .setContentTitle("Operit video test").build())
    }

    /** Runs capture and decode away from Android's main thread and persists measured results. */
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Thread {
            try {
                @Suppress("DEPRECATION")
                val grant = checkNotNull(intent?.getParcelableExtra<Intent>("grant"))
                val projection = checkNotNull(getSystemService(MediaProjectionManager::class.java)
                    .getMediaProjection(intent!!.getIntExtra("code", 0), grant))
                val manager = MediaProjectionCaptureManager(this, projection)
                try { VideoSmoke.runCapture(this, manager) }
                finally { manager.release(); projection.stop() }
            } catch (failure: Throwable) { VideoSmoke.report(this, JSONObject().put("error", android.util.Log.getStackTraceString(failure))) }
            finally { stopForeground(STOP_FOREGROUND_REMOVE); stopSelf() }
        }.start()
        return START_NOT_STICKY
    }

    /** Exposes no Binder endpoint from the isolated device fixture. */
    override fun onBind(intent: Intent?): IBinder? = null
}

/** Records hardware codec identity, real rendered output, timestamps and on-demand screenshot success. */
private object VideoSmoke {
    /** Verifies the production exact-display mirror without replacing its original Surface. */
    fun runMirror(context: Context, server: IUiServer) {
        val response = JSONObject(server.execute(JSONObject().put("operation", "launch")
            .put("component", "app.operit.videosmoke/app.operit.core.tools.system.MirrorSourceActivity").toString()))
        check(response.getBoolean("success")) { response.toString() }
        val window = response.getJSONObject("data")
        val id = window.getString("windowId")
        val width = window.getInt("sourceWidth"); val height = window.getInt("sourceHeight")
        val gpu = ProjectionGpuSurface(width, height)
        var encoder: ProjectionVideoEncoder? = null
        var codec: MediaCodec? = null
        try {
            server.attachVideoSurface(id, gpu.surface)
            encoder = ProjectionVideoEncoder(context, gpu, Rect(0, 0, width, height),
                JSONObject().put("maxWidth", 720).put("fps", 30).put("bitrateKbps", 2000)) {}
            val session = encoder.description()
            codec = decoder(session.getInt("width"), session.getInt("height"))
            val start = SystemClock.uptimeMillis()
            var encoded = 0; var rendered = 0; var sequence = 0L
            while (SystemClock.uptimeMillis() - start < 5000) {
                encoder.update(JSONObject().put("acknowledgedSequence", sequence).put("discardPending", false).put("paused", false)
                    .put("requestKeyFrame", encoded == 0).put("fps", 30).put("bitrateKbps", 2000))
                val batch = encoder.next()
                for (packet in packets(batch)) {
                    sequence = packet.sequence
                    rendered += feed(codec, packet); encoded++
                }
            }
            check(encoded >= 30 && rendered >= 30) { "Exact-display mirror has insufficient frames: $encoded/$rendered" }
            val bitmap = checkNotNull(gpu.snapshot())
            val colors = HashSet<Int>()
            for (y in 0 until bitmap.height step 40) for (x in 0 until bitmap.width step 40) colors.add(bitmap.getPixel(x, y))
            bitmap.recycle()
            check(colors.size > 3) { "Mirrored output is blank: ${colors.size} colors" }
            encoder.close(); encoder = null
            server.detachVideoSurface(id)
            val after = JSONObject(server.execute(JSONObject().put("operation", "windows").toString())).getJSONObject("data").getJSONArray("windows")
            check((0 until after.length()).any { after.getJSONObject(it).getString("windowId") == id }) { "Closing video destroyed its native source window" }
            report(context, JSONObject().put("passed", true).put("mode", "android-exact-display-mirror")
                .put("session", session).put("decoder", codec.name).put("encodedFrames", encoded)
                .put("renderedFrames", rendered).put("sampledColors", colors.size).put("sourceWindowPreserved", true))
        } finally {
            try { codec?.stop(); codec?.release() }
            finally { try { encoder?.close() } finally { try { server.detachVideoSurface(id) } finally { gpu.close() } } }
        }
    }

    /** Writes one atomic result in the fixture's private storage for the host-side test runner. */
    fun report(context: Context, result: JSONObject) {
        File(context.filesDir, "result.json").writeText(result.toString(2))
    }

    /** Selects a supported hardware-only AVC decoder and binds its real output Surface. */
    private fun decoder(width: Int, height: Int): MediaCodec {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height)
        val selected = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.first {
            !it.isEncoder && it.isHardwareAccelerated && it.supportedTypes.any { type -> type == MediaFormat.MIMETYPE_VIDEO_AVC } &&
                it.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC).isFormatSupported(format)
        }
        return MediaCodec.createByCodecName(selected.name).apply {
            configure(format, checkNotNull(VideoSmokeActivity.output), null, 0); start()
        }
    }

    private data class Packet(val data: ByteArray, val pts: Long, val sequence: Long, val key: Boolean)

    /** Decodes the production ODV2 framing without text or Base64 transformations. */
    private fun packets(bytes: ByteArray): List<Packet> {
        val input = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        check(input.int == 0x3256444f && input.int == 1)
        check(input.int == bytes.size - 12)
        input.position(32)
        val count = input.int
        check(count in 0..1)
        val packets = List(count) {
            val sequence = input.long; val pts = input.long; val flags = input.int; val size = input.int
            check(flags in 0..1 && size > 0 && size <= input.remaining())
            val data = ByteArray(size); input.get(data)
            Packet(data, pts, sequence, flags == 1)
        }
        check(!input.hasRemaining())
        return packets
    }

    /** Feeds one encoded access unit and renders every available decoded output frame. */
    private fun feed(codec: MediaCodec, packet: Packet): Int {
        val bytes = packet.data
        val input = codec.dequeueInputBuffer(500_000)
        check(input >= 0) { "Hardware decoder input stalled" }
        checkNotNull(codec.getInputBuffer(input)).put(bytes)
        codec.queueInputBuffer(input, 0, bytes.size, packet.pts, 0)
        var count = 0
        val info = MediaCodec.BufferInfo()
        while (true) {
            val output = codec.dequeueOutputBuffer(info, 20_000)
            if (output >= 0) { codec.releaseOutputBuffer(output, true); count++ }
            else if (output == MediaCodec.INFO_TRY_AGAIN_LATER) break
        }
        return count
    }

    /** Verifies sustained Android GPU capture, live bitrate changes, forced IDR and concurrent AI capture. */
    fun runCapture(context: Context, manager: MediaProjectionCaptureManager) {
        val session = manager.openVideo(null, JSONObject().put("maxWidth", 960).put("fps", 30).put("bitrateKbps", 2500))
        val codec = decoder(session.getInt("width"), session.getInt("height"))
        val start = SystemClock.uptimeMillis()
        val recorded = java.io.ByteArrayOutputStream()
        var frames = 0; var encoded = 0; var keys = 0; var sequence = 0L; var lastPts = -1L; var snapshot = false
        try {
            while (SystemClock.uptimeMillis() - start < 6000) {
                manager.updateVideo(session.getString("sessionId"), JSONObject().put("acknowledgedSequence", sequence).put("discardPending", false).put("paused", false)
                    .put("requestKeyFrame", encoded == 0 || encoded == 35).put("fps", 30)
                    .put("bitrateKbps", if (encoded < 35) 2500 else 1200))
                val batch = manager.nextVideo(session.getString("sessionId"))
                recorded.write(batch)
                for (packet in packets(batch)) {
                    check(packet.pts > lastPts) { "Encoder timestamps did not advance" }; lastPts = packet.pts
                    check(packet.sequence > sequence); sequence = packet.sequence
                    if (packet.key) keys++
                    frames += feed(codec, packet); encoded++
                }
                if (!snapshot && encoded >= 10) {
                    val bitmap = checkNotNull(manager.captureToBitmap()) { "AI snapshot unavailable during video" }
                    snapshot = bitmap.width > 0 && bitmap.height > 0; bitmap.recycle()
                }
            }
            check(encoded >= 35 && frames >= 30 && keys >= 2 && snapshot) { "Insufficient real video output: encoded=$encoded decoded=$frames keyframes=$keys snapshot=$snapshot" }
            File(context.filesDir, "android-video.odv").writeBytes(recorded.toByteArray())
            File(context.filesDir, "android-video-session.json").writeText(session.toString())
            report(context, JSONObject().put("passed", true).put("mode", "android-capture-decode").put("session", session)
                .put("decoder", codec.name).put("encodedFrames", encoded).put("renderedFrames", frames)
                .put("keyFrames", keys).put("snapshotDuringVideo", snapshot).put("elapsedMs", SystemClock.uptimeMillis() - start))
        } finally { codec.stop(); codec.release(); manager.closeVideo(session.getString("sessionId")) }
    }

    /** Verifies Windows hardware-encoded packets on Android's hardware decoder and native display. */
    fun runDecode(context: Context) {
        try {
            val input = ByteBuffer.wrap(File(context.filesDir, "windows-video.odv").readBytes()).order(ByteOrder.LITTLE_ENDIAN)
            check(input.int == 0x3256444f && input.int == 0)
            val metadata = ByteArray(input.int); input.get(metadata)
            val session = JSONObject(String(metadata, Charsets.UTF_8)).getJSONObject("result")
            val packets = mutableListOf<Packet>()
            while (input.hasRemaining()) {
                val start = input.position()
                check(input.int == 0x3256444f)
                val kind = input.int
                val size = input.int
                check(size >= 0 && size <= input.remaining())
                if (kind == 2) {
                    check(size in 64..(64 + 256 * 256 * 8))
                    input.position(input.position() + size)
                    continue
                }
                check(kind == 1)
                input.position(start)
                val frame = ByteArray(12 + size); input.get(frame)
                packets.addAll(packets(frame))
            }
            val codec = decoder(session.getInt("width"), session.getInt("height"))
            var rendered = 0
            try {
                for (packet in packets) rendered += feed(codec, packet)
                check(rendered >= 10) { "Windows stream produced only $rendered Android output frames" }
                report(context, JSONObject().put("passed", true).put("mode", "windows-to-android").put("encoder", session.getString("encoder"))
                    .put("decoder", codec.name).put("renderedFrames", rendered).put("packetCount", packets.size))
            } finally { codec.stop(); codec.release() }
        } catch (failure: Throwable) { report(context, JSONObject().put("error", android.util.Log.getStackTraceString(failure))) }
    }
}
