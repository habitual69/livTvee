package dev.livtvee.tv.providers

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.nio.file.Files

/** Hits the real services. Run with LIVTVEE_NET=1 ./gradlew testDebugUnitTest --tests '*LiveSources*'. */
class LiveSourcesTest {
    private val enabled = System.getenv("LIVTVEE_NET") == "1"

    @Test
    fun samsungCatalogAndGuide(): Unit = runBlocking {
        assumeTrue(enabled)
        val c = Samsung.fetchChannels()
        val epg = Samsung.fetchEpg(Files.createTempDirectory("livtvee-sam").toFile(), "in")
        println("Samsung: ${c.channels.size} channels, ${c.regions.size} regions, ${c.channels.count { it.isDrm }} DRM, guide for ${epg.size}")
        assertTrue(c.channels.size > 100)
        assertTrue(c.channels.any { it.id == "sam:IN2100002GD" })
    }

    @Test
    fun iptvOrgCatalogAndGuide(): Unit = runBlocking {
        assumeTrue(enabled)
        val dir = Files.createTempDirectory("livtvee-net").toFile()
        val cat = IptvOrg.fetchCatalog(IptvOrg.Request(true, listOf("IN"), true, emptyList(), dir))
        println("iptv-org IN: ${cat.channels.size} channels, ${cat.countries.size} countries, warnings ${cat.warnings}")
        assertTrue(cat.channels.size > 50)
        val t = System.currentTimeMillis()
        val guide = IptvOrg.fetchGuide(IptvOrg.GuideRequest(true, listOf("IN"), emptyList(), dir), cat.guideIndex)
        println("epgshare01 IN: ${guide.epg.size} channels matched in ${System.currentTimeMillis() - t} ms, warnings ${guide.warnings}")
        dir.deleteRecursively()
    }
}
