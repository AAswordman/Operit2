package app.operit

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoContactSheetTest {
    @Test fun neverSamplesPastEndOrAllocatesPerSecond() {
        assertEquals(listOf(0L), VideoContactSheet.times(1))
        assertEquals(listOf(500L, 1500L), VideoContactSheet.times(2000))
        val samples = VideoContactSheet.times(120000)
        assertEquals(12, samples.size)
        assertEquals(5000L, samples.first())
        assertEquals(115000L, samples.last())
        assertTrue(samples.zipWithNext().all { it.first < it.second })
    }

    @Test(expected = IllegalArgumentException::class)
    fun invalidDurationIsRejected() {
        VideoContactSheet.times(0)
    }
}
