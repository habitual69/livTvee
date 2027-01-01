package dev.livtvee.tv.playback

import org.junit.Assert.assertEquals
import org.junit.Test

class PlayerBufferTest {
    private val mb = 1024 * 1024

    @Test
    fun bufferIsAQuarterOfTheHeapWithinLimits() {
        assertEquals(32 * mb, PlayerHost.bufferBytesFor(128)) // the TCL set that ran out of memory
        assertEquals(16 * mb, PlayerHost.bufferBytesFor(48))
        assertEquals(64 * mb, PlayerHost.bufferBytesFor(512))
    }
}
