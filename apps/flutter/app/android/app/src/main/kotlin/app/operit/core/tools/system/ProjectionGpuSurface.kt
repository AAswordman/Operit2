package app.operit.core.tools.system

import android.graphics.Bitmap
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.opengl.EGLExt
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.FutureTask
import java.util.concurrent.TimeUnit

/** Fans one authorized projection texture into hardware video and on-demand AI snapshots. */
internal class ProjectionGpuSurface(private val width: Int, private val height: Int) {
    private val thread = HandlerThread("OperitProjectionGpu").apply { start() }
    private val handler = Handler(thread.looper)
    private lateinit var display: EGLDisplay
    private lateinit var config: EGLConfig
    private lateinit var context: EGLContext
    private lateinit var parking: EGLSurface
    private lateinit var texture: SurfaceTexture
    lateinit var surface: Surface
        private set
    private var video: EGLSurface? = null
    private var videoWidth = 0
    private var videoHeight = 0
    private var crop = Rect(0, 0, width, height)
    private var fps = 30
    private var admitVideo: (() -> Boolean)? = null
    private var lastFrameNs = 0L
    private var ready = false
    private var failure: Throwable? = null
    private var program = 0
    private var textureId = 0
    private val matrix = FloatArray(16)
    private val vertices = ByteBuffer.allocateDirect(8 * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()
        .apply { put(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f)); position(0) }
    private val coordinates = ByteBuffer.allocateDirect(8 * 4).order(ByteOrder.nativeOrder()).asFloatBuffer()

    /** Creates a recordable EGL context before exposing the MediaProjection input Surface. */
    init { call { initialize() } }

    /** Runs all EGL work on the single context owner and propagates failures to the caller. */
    private fun <T> call(block: () -> T): T {
        val task = FutureTask(block)
        check(handler.post(task)) { "Projection GPU owner has stopped" }
        return task.get(5, TimeUnit.SECONDS)
    }

    /** Compiles one required GPU shader, preserving the native compile diagnostic. */
    private fun shader(type: Int, source: String): Int {
        val id = GLES20.glCreateShader(type)
        GLES20.glShaderSource(id, source); GLES20.glCompileShader(id)
        val status = IntArray(1); GLES20.glGetShaderiv(id, GLES20.GL_COMPILE_STATUS, status, 0)
        check(status[0] != 0) { GLES20.glGetShaderInfoLog(id) }
        return id
    }

    /** Allocates a single external texture that never reads back pixels during video delivery. */
    private fun initialize() {
        display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        val version = IntArray(2)
        check(EGL14.eglInitialize(display, version, 0, version, 1)) { "EGL initialization failed" }
        val choices = arrayOfNulls<EGLConfig>(1); val count = IntArray(1)
        check(EGL14.eglChooseConfig(display, intArrayOf(EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8,
            EGL14.EGL_BLUE_SIZE, 8, EGL14.EGL_ALPHA_SIZE, 8, EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT, 0x3142, 1, EGL14.EGL_NONE),
            0, choices, 0, 1, count, 0) && count[0] == 1) { "A recordable EGL surface is required" }
        config = checkNotNull(choices[0])
        context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT,
            intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0)
        parking = EGL14.eglCreatePbufferSurface(display, config,
            intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
        check(EGL14.eglMakeCurrent(display, parking, parking, context)) { "Could not bind projection EGL context" }
        val ids = IntArray(1); GLES20.glGenTextures(1, ids, 0); textureId = ids[0]
        GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, textureId)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
        GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
        val vertex = shader(GLES20.GL_VERTEX_SHADER, "attribute vec2 p; attribute vec2 t; uniform mat4 m; varying vec2 uv; void main(){gl_Position=vec4(p,0.,1.);uv=(m*vec4(t,0.,1.)).xy;}")
        val fragment = shader(GLES20.GL_FRAGMENT_SHADER, "#extension GL_OES_EGL_image_external : require\nprecision mediump float; uniform samplerExternalOES s; varying vec2 uv; void main(){gl_FragColor=texture2D(s,uv);}")
        program = GLES20.glCreateProgram(); GLES20.glAttachShader(program, vertex); GLES20.glAttachShader(program, fragment)
        GLES20.glLinkProgram(program); GLES20.glDeleteShader(vertex); GLES20.glDeleteShader(fragment)
        val linked = IntArray(1); GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, linked, 0)
        check(linked[0] != 0) { GLES20.glGetProgramInfoLog(program) }
        texture = SurfaceTexture(textureId).apply {
            setDefaultBufferSize(width, height)
            setOnFrameAvailableListener({
                try {
                    check(EGL14.eglMakeCurrent(display, parking, parking, context))
                    updateTexImage(); getTransformMatrix(matrix); ready = true
                    val output = video
                    if (output != null && timestamp - lastFrameNs >= 1_000_000_000L / fps && admitVideo?.invoke() == true) {
                        draw(output, videoWidth, videoHeight, crop)
                        EGLExt.eglPresentationTimeANDROID(display, output, timestamp)
                        check(EGL14.eglSwapBuffers(display, output)) { "Encoder surface submission failed" }
                        lastFrameNs = timestamp
                    }
                } catch (error: Throwable) { failure = error }
            }, handler)
        }
        surface = Surface(texture)
    }

    /** Draws the requested source rectangle directly to the chosen EGL output surface. */
    private fun draw(output: EGLSurface, outputWidth: Int, outputHeight: Int, bounds: Rect) {
        check(EGL14.eglMakeCurrent(display, output, output, context))
        GLES20.glViewport(0, 0, outputWidth, outputHeight); GLES20.glUseProgram(program)
        val left = bounds.left.toFloat() / width; val right = bounds.right.toFloat() / width
        val top = 1f - bounds.top.toFloat() / height; val bottom = 1f - bounds.bottom.toFloat() / height
        coordinates.position(0); coordinates.put(floatArrayOf(left, bottom, right, bottom, left, top, right, top)); coordinates.position(0)
        val position = GLES20.glGetAttribLocation(program, "p"); val uv = GLES20.glGetAttribLocation(program, "t")
        GLES20.glEnableVertexAttribArray(position); GLES20.glEnableVertexAttribArray(uv)
        GLES20.glVertexAttribPointer(position, 2, GLES20.GL_FLOAT, false, 0, vertices)
        GLES20.glVertexAttribPointer(uv, 2, GLES20.GL_FLOAT, false, 0, coordinates)
        GLES20.glUniformMatrix4fv(GLES20.glGetUniformLocation(program, "m"), 1, false, matrix, 0)
        GLES20.glActiveTexture(GLES20.GL_TEXTURE0); GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, textureId)
        GLES20.glUniform1i(GLES20.glGetUniformLocation(program, "s"), 0)
        GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        check(GLES20.glGetError() == GLES20.GL_NO_ERROR) { "Projection GPU rendering failed" }
    }

    /** Attaches exactly one encoder without creating another MediaProjection virtual display. */
    fun attach(output: Surface, outputWidth: Int, outputHeight: Int, bounds: Rect, rate: Int, admit: () -> Boolean) = call {
        check(video == null) { "Another video session owns this projection" }
        check(Rect(0, 0, width, height).contains(bounds)) { "Selected window is outside this projection" }
        video = EGL14.eglCreateWindowSurface(display, config, output, intArrayOf(EGL14.EGL_NONE), 0)
        check(video != EGL14.EGL_NO_SURFACE) { "Could not bind hardware encoder surface" }
        admitVideo = admit
        videoWidth = outputWidth; videoHeight = outputHeight; crop = Rect(bounds); fps = rate; lastFrameNs = 0
    }

    /** Changes GPU submission pacing without stopping capture or reallocating encoder surfaces. */
    fun setFrameRate(rate: Int) = call { fps = rate; failure?.let { throw it } }

    /** Detaches the encoder before its input Surface is released. */
    fun detach() = call {
        check(EGL14.eglMakeCurrent(display, parking, parking, context))
        video?.let { EGL14.eglDestroySurface(display, it) }; video = null; admitVideo = null
    }

    /** Reads pixels only for an explicitly requested AI screenshot, never for video frames. */
    fun snapshot(): Bitmap? = call {
        failure?.let { throw it }
        if (!ready) return@call null
        val target = EGL14.eglCreatePbufferSurface(display, config,
            intArrayOf(EGL14.EGL_WIDTH, width, EGL14.EGL_HEIGHT, height, EGL14.EGL_NONE), 0)
        try {
            draw(target, width, height, Rect(0, height, width, 0))
            val pixels = ByteBuffer.allocateDirect(width * height * 4).order(ByteOrder.nativeOrder())
            GLES20.glReadPixels(0, 0, width, height, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, pixels)
            check(GLES20.glGetError() == GLES20.GL_NO_ERROR) { "GPU snapshot readback failed" }
            Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).apply { copyPixelsFromBuffer(pixels) }
        } finally {
            EGL14.eglMakeCurrent(display, parking, parking, context); EGL14.eglDestroySurface(display, target)
        }
    }

    /** Releases capture input, encoder output and EGL resources on their owning thread. */
    fun close() {
        try { call {
            video?.let { EGL14.eglDestroySurface(display, it) }; video = null; admitVideo = null
            surface.release(); texture.release(); GLES20.glDeleteProgram(program)
            GLES20.glDeleteTextures(1, intArrayOf(textureId), 0)
            EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            EGL14.eglDestroySurface(display, parking); EGL14.eglDestroyContext(display, context); EGL14.eglTerminate(display)
        } } finally { thread.quitSafely() }
    }
}
