package app.operit.core.tools.system

import android.content.Context
import android.graphics.Rect
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.view.Surface
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.mockito.ArgumentMatchers
import org.mockito.Mockito

/** Tests negotiation and encoder ownership with mocked Android framework boundaries. */
class ProjectionVideoEncoderTest {
    private class Fixture {
        val context = Mockito.mock(Context::class.java)
        val gpu = Mockito.mock(ProjectionGpuSurface::class.java)
        val bounds = Mockito.mock(Rect::class.java)
        val codec = Mockito.mock(MediaCodec::class.java)
        val surface = Mockito.mock(Surface::class.java)
        val format = Mockito.mock(MediaFormat::class.java)
        val looper = Mockito.mock(Looper::class.java)
        var configuredFps = 0
        var formatFps = 0

        init {
            Mockito.`when`(context.getSystemService(PowerManager::class.java))
                .thenReturn(Mockito.mock(PowerManager::class.java))
            Mockito.`when`(bounds.width()).thenReturn(720)
            Mockito.`when`(bounds.height()).thenReturn(1542)
            Mockito.`when`(codec.createInputSurface()).thenReturn(surface)
            Mockito.`when`(codec.name).thenReturn("test")
            Mockito.doAnswer {
                if (it.getArgument<String>(0) == MediaFormat.KEY_FRAME_RATE) {
                    formatFps = it.getArgument<Int>(1)
                }
                null
            }.`when`(format).setInteger(ArgumentMatchers.anyString(), ArgumentMatchers.anyInt())
            Mockito.`when`(format.getInteger(MediaFormat.KEY_FRAME_RATE)).thenAnswer { formatFps }
            Mockito.doAnswer { configuredFps = formatFps; null }.`when`(codec)
                .configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        }

        fun info(name: String, maxFps: Int, hardware: Boolean = true): MediaCodecInfo {
            val info = Mockito.mock(MediaCodecInfo::class.java)
            val caps = Mockito.mock(MediaCodecInfo.CodecCapabilities::class.java)
            Mockito.`when`(info.name).thenReturn(name)
            Mockito.`when`(info.isEncoder).thenReturn(true)
            Mockito.`when`(info.isHardwareAccelerated).thenReturn(hardware)
            Mockito.`when`(info.supportedTypes).thenReturn(arrayOf(MediaFormat.MIMETYPE_VIDEO_AVC))
            Mockito.`when`(info.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC)).thenReturn(caps)
            Mockito.`when`(caps.isFormatSupported(format)).thenAnswer { formatFps in 1..maxFps }
            return info
        }

        fun open(fps: Int = 60) = ProjectionVideoEncoder(
            context, gpu, bounds,
            JSONObject().put("maxWidth", 2560).put("fps", fps).put("bitrateKbps", 12000),
            sdkInt = 31, onClosed = {},
        )

        fun feedback(fps: Int) = JSONObject().put("paused", false).put("fps", fps)
            .put("bitrateKbps", 12000).put("discardPending", false).put("requestKeyFrame", false)

        fun run(
            infos: Array<MediaCodecInfo>,
            createFails: Boolean = false,
            body: (org.mockito.MockedStatic<MediaCodec>, org.mockito.MockedConstruction<HandlerThread>) -> Unit,
        ) {
            Mockito.mockStatic(SystemClock::class.java).use { clock ->
                clock.`when`<Long> { SystemClock.uptimeMillis() }.thenReturn(0L)
                Mockito.mockStatic(MediaFormat::class.java).use { formats ->
                    formats.`when`<MediaFormat> {
                        MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, 720, 1542)
                    }.thenReturn(format)
                    Mockito.mockConstruction(MediaCodecList::class.java) { list, _ ->
                        Mockito.`when`(list.codecInfos).thenReturn(infos)
                    }.use {
                        Mockito.mockStatic(MediaCodec::class.java).use { codecs ->
                            val creation = codecs.`when`<MediaCodec> { MediaCodec.createByCodecName(ArgumentMatchers.anyString()) }
                            if (createFails) creation.thenThrow(IllegalStateException("codec creation failed"))
                            else creation.thenReturn(codec)
                            Mockito.mockConstruction(HandlerThread::class.java) { thread, _ ->
                                Mockito.`when`(thread.looper).thenReturn(looper)
                            }.use { threads ->
                                Mockito.mockConstruction(Handler::class.java).use {
                                    body(codecs, threads)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    @Test fun lowerFrameRateReusesHardwareAndClampsLaterFeedback() {
        val f = Fixture()
        // Reporter device: ceil(720/16)*ceil(1542/16) blocks per frame,
        // at most 245760 blocks per second.
        val maxFps = 245760 / (((720 + 15) / 16) * ((1542 + 15) / 16))
        f.run(arrayOf(f.info("software", 60, hardware = false), f.info("slower", 50), f.info("hardware", maxFps))) { codecs, threads ->
            val encoder = f.open()
            try {
                codecs.verify { MediaCodec.createByCodecName("hardware") }
                assertEquals(56, f.configuredFps)
                Mockito.verify(f.format).setInteger(MediaFormat.KEY_BIT_RATE, 12000000)
                Mockito.verify(f.format).setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                val attach = Mockito.mockingDetails(f.gpu).invocations.single { it.method.name == "attach" }
                assertSame(f.surface, attach.arguments[0])
                assertEquals(720, attach.arguments[1])
                assertEquals(1542, attach.arguments[2])
                assertSame(f.bounds, attach.arguments[3])
                assertEquals(56, attach.arguments[4])
                encoder.update(f.feedback(60))
                encoder.update(f.feedback(24))
                encoder.update(f.feedback(60))
                val order = Mockito.inOrder(f.gpu)
                order.verify(f.gpu).setFrameRate(56)
                order.verify(f.gpu).setFrameRate(24)
                order.verify(f.gpu).setFrameRate(56)
            } finally {
                encoder.close()
            }
            Mockito.verify(threads.constructed().single()).quitSafely()
            Mockito.verify(f.surface).release()
        }
    }

    @Test fun exactRateOnLaterHardwareWinsAndOrdinaryFeedbackIsUnchanged() {
        val f = Fixture()
        f.run(arrayOf(f.info("slower", 56), f.info("fast", 60))) { codecs, _ ->
            val encoder = f.open()
            try {
                codecs.verify { MediaCodec.createByCodecName("fast") }
                assertEquals(60, f.configuredFps)
                encoder.update(f.feedback(30))
                encoder.update(f.feedback(60))
                Mockito.verify(f.gpu).setFrameRate(30)
                Mockito.verify(f.gpu).setFrameRate(60)
            } finally { encoder.close() }
        }
    }

    @Test fun unsupportedFormatNeverStartsCallbackThreadOrAllocatesCodec() {
        val f = Fixture()
        f.run(arrayOf(f.info("software", 60, hardware = false), f.info("unsupported", 0))) { codecs, threads ->
            val result = assertThrows(IllegalStateException::class.java) { f.open() }
            assertEquals("No hardware AVC Surface encoder supports the selected dimensions and frame rate", result.message)
            codecs.verifyNoInteractions()
            threads.constructed().forEach { Mockito.verify(it, Mockito.never()).start() }
            Mockito.verifyNoInteractions(f.gpu)
        }
    }

    @Test fun codecCreationFailureNeverStartsCallbackThread() {
        val f = Fixture()
        f.run(arrayOf(f.info("hardware", 60)), createFails = true) { _, threads ->
            val result = assertThrows(IllegalStateException::class.java) { f.open() }
            assertEquals("codec creation failed", result.message)
            threads.constructed().forEach { Mockito.verify(it, Mockito.never()).start() }
            Mockito.verifyNoInteractions(f.gpu)
        }
    }

    @Test fun failedConfigurationStillReleasesCodecAndCallbackThread() {
        val f = Fixture()
        val failure = IllegalStateException("configure failed")
        Mockito.doThrow(failure).`when`(f.codec)
            .configure(f.format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        f.run(arrayOf(f.info("hardware", 60))) { _, threads ->
            assertSame(failure, assertThrows(IllegalStateException::class.java) { f.open() })
            val thread = threads.constructed().single()
            Mockito.verify(thread).start()
            Mockito.verify(thread).quitSafely()
            Mockito.verify(f.codec).release()
            Mockito.verifyNoInteractions(f.gpu)
        }
    }

    @Test fun lowestSupportedRateIsStillBoundedAndCapabilitiesAreReused() {
        val f = Fixture()
        val info = f.info("hardware", 1)
        f.run(arrayOf(info)) { codecs, _ ->
            val encoder = f.open(120)
            try {
                codecs.verify { MediaCodec.createByCodecName("hardware") }
                assertEquals(1, f.configuredFps)
                Mockito.verify(info).getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC)
                encoder.update(f.feedback(120))
                Mockito.verify(f.gpu).setFrameRate(1)
            } finally { encoder.close() }
        }
    }
}
