package dev.livtvee.tv.core

import okio.Buffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.HttpURLConnection
import java.net.URL

class DebugLogTest {
    @Test
    fun privatePartsAreTakenOut() {
        assertEquals(
            "hls=https://c.jio.com/bpk-tv/Sony_HD_MOB/index.m3u8?… key=null",
            DebugLog.clean("hls=https://c.jio.com/bpk-tv/Sony_HD_MOB/index.m3u8?__hdnea__=st=1~hmac=ab key=null"),
        )
        assertEquals("sent to # and #", DebugLog.clean("sent to +919876543210 and 9876543210"))
        val token = "eyJhbGciOiJIUzI1NiJ9.eyJkYXRhIjp7fX0.c2ln-_"
        assertFalse(DebugLog.clean("token $token").contains("eyJ"))
        assertEquals("id …", DebugLog.clean("id 3f2b9c1d7a6e4f508b1c2d3e4f5a6b7c"))
        val plain = "geturl v1 app ch=144 -> 403 (3012: No eligible plans found)"
        assertEquals(plain, DebugLog.clean(plain))
    }

    @Test
    fun uploadAnswersTheFormsQuestion() {
        assertNull(LogUpload.request("", "log"))
        assertNull(LogUpload.request("https://docs.google.com/forms/d/e/ID/viewform", "log"))
        val req = LogUpload.request("https://docs.google.com/forms/d/e/ID/viewform?usp=pp_url&entry.123=x", "a & b")!!
        assertEquals("https://docs.google.com/forms/d/e/ID/formResponse", req.url.toString())
        assertEquals("entry.123=a+%26+b", Buffer().also { req.body!!.writeTo(it) }.readUtf8())
    }

    @Test
    fun serverAnswersOnlyTheAddressItShows() {
        val server = LogServer { "line <1>" }
        try {
            val address = server.address ?: return // no local network here
            fun get(url: String) = (URL(url).openConnection() as HttpURLConnection).run {
                responseCode to runCatching { inputStream.bufferedReader().readText() }.getOrNull()
            }
            assertTrue(get(address).second!!.contains("line &lt;1>"))
            assertEquals(200 to "line <1>", get("$address/livtvee-log.txt"))
            val other = get(address.substringBeforeLast('/') + "/")
            assertEquals(404, other.first)
            assertNull(other.second)
        } finally {
            server.close()
        }
    }
}
