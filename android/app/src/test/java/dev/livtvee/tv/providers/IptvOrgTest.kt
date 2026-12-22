package dev.livtvee.tv.providers

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class IptvOrgTest {
    private val channels = """[
      {"id":"A.in","name":"Alpha","country":"IN","categories":["news"],"is_nsfw":false,"closed":null},
      {"id":"B.us","name":"Bravo","country":"US","categories":[],"is_nsfw":false,"closed":null},
      {"id":"C.in","name":"Closed","country":"IN","categories":[],"is_nsfw":false,"closed":"2020-01-01"},
      {"id":"D.in","name":"Adult","country":"IN","categories":["xxx"],"is_nsfw":true,"closed":null},
      {"id":"E.in","name":"NoStream","country":"IN","categories":[],"is_nsfw":false,"closed":null}
    ]""".toByteArray()
    private val streams = """[
      {"channel":"A.in","feed":null,"url":"https://a/low.m3u8","quality":"480p","labels":[],"user_agent":null,"referrer":null},
      {"channel":"A.in","feed":null,"url":"https://a/hd.m3u8","quality":"1080p","labels":[],"user_agent":"UA","referrer":"https://r/"},
      {"channel":"A.in","feed":null,"url":"https://a/geo.m3u8","quality":"2160p","labels":["Geo-blocked"],"user_agent":null,"referrer":null},
      {"channel":"B.us","feed":null,"url":"https://b/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
      {"channel":"C.in","feed":null,"url":"https://c/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
      {"channel":"D.in","feed":null,"url":"https://d/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null},
      {"channel":null,"feed":null,"title":"Loose","url":"https://l/x.m3u8","quality":null,"labels":[],"user_agent":null,"referrer":null}
    ]""".toByteArray()
    private val logos = """[{"channel":"A.in","feed":null,"in_use":true,"url":"https://logo/a.png"}]""".toByteArray()
    private val countries = """[{"name":"India","code":"IN"},{"name":"United States","code":"US"}]""".toByteArray()
    private val categories = """[{"id":"news","name":"News"}]""".toByteArray()

    @Test
    fun orgCatalogJoinsFiltersAndPicksBestStream() {
        val org = IptvOrg.buildOrgCatalog(channels, streams, logos, countries, categories, listOf("IN"), true)
        assertEquals(1, org.guideIndex.size)
        assertEquals("iptv:A.in", org.guideIndex[0].appId)
        assertEquals(1, org.channels.size)
        val a = org.channels[0]
        assertEquals("iptv:A.in", a.id)
        assertEquals("https://a/hd.m3u8", a.streamUrl)
        assertTrue(a.isHd)
        assertEquals("News", a.group)
        assertEquals("https://logo/a.png", a.logoUrl)
        assertEquals("IN", a.regionOrLang)
        assertEquals(2, a.httpHeaders.size)
        assertEquals(listOf("IN" to "India", "US" to "United States"), org.countries)

        // No country filter: every country plus streams without a channel record; NSFW when allowed.
        val all = IptvOrg.buildOrgCatalog(channels, streams, logos, countries, categories, emptyList(), false).channels
        assertEquals(listOf("Adult", "Alpha", "Bravo", "Loose"), all.map { it.name })
    }

    @Test
    fun matchKeyIgnoresNoiseWordsAndCountry() {
        assertEquals("zeenews", IptvOrg.matchKey("Zee News HD", "IN"))
        assertEquals("zeenews", IptvOrg.matchKey("ZEE NEWS", "IN"))
        assertEquals("colorsindia", IptvOrg.matchKey("Colors TV India", "IN"))
        assertEquals("colors", IptvOrg.matchKey("Colors.HD.in", "IN"))
        assertEquals("colors", IptvOrg.matchKey("Colors", "IN"))
    }

    @Test
    fun epgshareListingPicksCountryFiles() {
        val listing = """<a href="epg_ripper_IN1.xml.gz">x</a> <a href="epg_ripper_IN2.xml.gz">
            epg_ripper_IN4.xml.gz epg_ripper_IN9.xml.gz epg_ripper_INDIA_X1.xml.gz epg_ripper_UK1.xml.gz
            epg_ripper_US_LOCALS1.xml.gz epg_ripper_US2.xml.gz"""
        assertEquals(
            listOf("epg_ripper_IN1.xml.gz", "epg_ripper_IN2.xml.gz", "epg_ripper_IN4.xml.gz"),
            IptvOrg.epgshareFilesFor(listing, "in"),
        )
        assertEquals(listOf("epg_ripper_UK1.xml.gz"), IptvOrg.epgshareFilesFor(listing, "GB"))
        assertEquals(listOf("epg_ripper_US2.xml.gz", "epg_ripper_US_LOCALS1.xml.gz"), IptvOrg.epgshareFilesFor(listing, "US"))
        assertTrue(IptvOrg.epgshareFilesFor(listing, "FR").isEmpty())
    }

    @Test
    fun qualityHeightReadsLabels() {
        assertEquals(1080, IptvOrg.qualityHeight("1080p"))
        assertEquals(576, IptvOrg.qualityHeight("576i"))
        assertEquals(0, IptvOrg.qualityHeight(null))
    }

    @Test
    fun guideMatchesByIdNameAndIdWords() {
        val index = listOf(
            IptvOrg.GuideIndexEntry("iptv:ZeeNews.in", "ZeeNews.in", "IN", listOf("Zee News")),
            IptvOrg.GuideIndexEntry("iptv:Colors.in", "Colors.in", "IN", listOf("Colors")),
            IptvOrg.GuideIndexEntry("iptv:Aaj.in", "AajTak.in", "IN", listOf("Aaj Tak")),
        )
        val xml = """<tv>
  <channel id="zeenews.in"><display-name>whatever</display-name></channel>
  <channel id="x1"><display-name>COLORS HD</display-name></channel>
  <channel id="Aaj.Tak.HD.in"></channel>
  <programme channel="zeenews.in" start="20261218140000 +0000" stop="20261218150000 +0000"><title>Z</title></programme>
  <programme channel="x1" start="20261218140000 +0000" stop="20261218150000 +0000"><title>C</title></programme>
  <programme channel="Aaj.Tak.HD.in" start="20261218140000 +0000" stop="20261218150000 +0000"><title>A</title></programme>
</tv>""".toByteArray()
        val out = IptvOrg.matchGuide(xml.inputStream().reader(), index, "IN", 0, Long.MAX_VALUE)
        assertEquals(setOf("iptv:ZeeNews.in", "iptv:Colors.in", "iptv:Aaj.in"), out.keys)
    }
}
