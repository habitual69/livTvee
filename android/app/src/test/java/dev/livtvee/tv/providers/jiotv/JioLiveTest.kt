package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.JioCredentials
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

/**
 * Hits JioTV's public channel list and guide (no sign-in). Run with
 * LIVTVEE_NET=1 gradle testDebugUnitTest --tests '*JioLive*'.
 */
class JioLiveTest {
    private val enabled = System.getenv("LIVTVEE_NET") == "1"

    private class NoStore : JioTokenStore {
        override fun load() = JioCredentials()
        override fun save(c: JioCredentials) = Unit
        override fun clear() = Unit
    }

    @Test
    fun publicChannelsAndGuide(): Unit = runBlocking {
        assumeTrue(enabled)
        val api = JioApi(JioAuth(NoStore(), "0123456789abcdef"))
        val channels = api.fetchChannels().getOrThrow()
        println("JioTV: ${channels.size} channels, ${channels.count { it.isDrm }} DRM")
        assertTrue(channels.size > 100)
        assertTrue(channels.all { it.id == "jio:${it.rawId}" })
        val guide = api.fetchEpg("143")
        println("JioTV guide for 143: ${guide.size} programmes")
    }
}
