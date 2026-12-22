package dev.livtvee.tv.core

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.util.zip.GZIPOutputStream

class TextTest {
    @Test
    fun fnvMatchesTheReferenceValues() {
        assertEquals("cbf29ce484222325", fnvHex(""))
        assertEquals("af63dc4c8601ec8c", fnvHex("a"))
    }

    @Test
    fun gunzipOnlyWhenCompressed() {
        val plain = "hello".toByteArray()
        val gz = ByteArrayOutputStream().also { o -> GZIPOutputStream(o).use { it.write(plain) } }.toByteArray()
        assertArrayEquals(plain, maybeGunzip(gz))
        assertArrayEquals(plain, maybeGunzip(plain))
    }

    @Test
    fun settingsKeepDefaultsForMissingFields() {
        val s = AppJson.decodeFromString(AppSettings.serializer(), """{"favorites":["sam:x"],"unknown":1}""")
        assertEquals(listOf("sam:x"), s.favorites)
        assertEquals(listOf("all"), s.samsungRegions)
        assertEquals(true, s.iptvHideNsfw)
    }
}
