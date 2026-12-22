package dev.livtvee.tv.providers

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SamsungTest {
    @Test
    fun catalogBuildsChannelsRegionsAndInlineGuide() {
        val json = """{
          "slug": "stvp-{id}",
          "headers": {"user-agent": "UA/1"},
          "regions": {
            "in": {"name": "India", "channels": {
              "IN100": {"name": "News HD", "logo": "https://l/1.png", "group": "News", "chno": "12",
                        "programs": [[1797604200, "First"], [1797607800, "Second"]]},
              "IN200": {"name": "Movies", "chno": 3, "license_url": "https://lic/x", "url": "https://s/x.mpd"}
            }},
            "us": {"channels": {}}
          }
        }"""
        val c = Samsung.parseCatalog(json)
        assertEquals(listOf("Movies", "News HD"), c.channels.map { it.name })
        val news = c.channels[1]
        assertEquals("sam:IN100", news.id)
        assertEquals("https://jmp2.uk/stvp-IN100", news.streamUrl)
        assertEquals(12, news.channelNo)
        assertTrue(news.isHd)
        assertNull(news.licenseUrl)
        val movies = c.channels[0]
        assertTrue(movies.isDrm)
        assertEquals("https://s/x.mpd", movies.streamUrl)
        assertEquals(listOf("in" to "India", "us" to "US"), c.regions)
        val guide = c.inlineEpg.getValue("sam:IN100")
        assertEquals(1_797_604_200_000L, guide[0].startMs)
        assertEquals(1_797_607_800_000L, guide[0].endMs)
        assertEquals(1_797_607_800_000L + 3_600_000, guide[1].endMs)
        assertEquals("UA/1", Samsung.streamHeaders(c.headers)["user-agent"])
        assertEquals(Samsung.DEFAULT_STREAM_UA, Samsung.streamHeaders(emptyMap())["User-Agent"])
    }

    @Test
    fun olderCatalogWithoutRootFieldsStillLoads() {
        val json = """{"gb": {"name": "UK", "channels": {"GB1": {"name": "One"}}}}"""
        val c = Samsung.parseCatalog(json)
        assertEquals("https://jmp2.uk/stvp-GB1", c.channels.single().streamUrl)
    }
}
