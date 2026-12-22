package dev.livtvee.tv.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdatesTest {
    private val sum = "72b4d597bd5ad8ab4805b03558303f1388595d2e218e3defe057ccd14c1484f7"

    private fun release(tag: String = "v0.3.0", draft: Boolean = false, pre: Boolean = false, apk: Boolean = true) = """
        {"tag_name":"$tag","draft":$draft,"prerelease":$pre,"html_url":"https://example.org/r","assets":[
          {"name":"livtvee-$tag-windows-x64.zip","size":10,"browser_download_url":"https://example.org/win.zip"},
          ${if (apk) """{"name":"livtvee-$tag-android-tv.apk","size":3510556,"browser_download_url":"https://example.org/tv.apk"},""" else ""}
          {"name":"livtvee-$tag-android-tv.apk.sha256","size":96,"browser_download_url":"https://example.org/tv.apk.sha256"}
        ]}
    """.trimIndent()

    @Test fun parsesTheApkAndItsChecksum() {
        val info = Updates.parseLatest(release())!!
        assertEquals("0.3.0", info.version)
        assertEquals("https://example.org/tv.apk", info.apkUrl)
        assertEquals("livtvee-v0.3.0-android-tv.apk", info.apkName)
        assertEquals(3510556L, info.sizeBytes)
        assertEquals("https://example.org/tv.apk.sha256", info.checksumUrl)
    }

    @Test fun ignoresDraftsPreReleasesAndReleasesWithoutAnApk() {
        assertNull(Updates.parseLatest(release(draft = true)))
        assertNull(Updates.parseLatest(release(pre = true)))
        assertNull(Updates.parseLatest(release(apk = false)))
        assertNull(Updates.parseLatest("not json"))
        assertNull(Updates.parseLatest("""{"message":"API rate limit exceeded"}"""))
    }

    @Test fun comparesVersionsByNumber() {
        assertTrue(Updates.isNewer("0.3.0", "0.2.0"))
        assertTrue(Updates.isNewer("v0.10.0", "0.9.9"))
        assertTrue(Updates.isNewer("1.0", "0.99.99"))
        assertTrue(Updates.isNewer("0.2.1", "0.2"))
        assertFalse(Updates.isNewer("0.2.0", "0.2.0"))
        assertFalse(Updates.isNewer("v0.2.0", "0.2.0-debug"))
        assertFalse(Updates.isNewer("0.1.9", "0.2.0"))
        assertFalse(Updates.isNewer("next", "0.2.0"))
    }

    @Test fun readsSha256sumLines() {
        assertEquals(sum, Updates.parseChecksum("$sum  livtvee-v0.2.0-android-tv.apk\n"))
        assertEquals(sum, Updates.parseChecksum(sum.uppercase()))
        assertNull(Updates.parseChecksum("not a hash"))
        assertNull(Updates.parseChecksum(""))
    }
}
