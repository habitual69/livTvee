package dev.livtvee.tv.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class XmltvTest {
    @Test
    fun timeParsesUtcOffset() {
        assertNotNull(Xmltv.parseTime("20261218143000 +0000"))
        assertNotNull(Xmltv.parseTime("20261218143000+0530"))
        assertNull(Xmltv.parseTime("garbage"))
        // 2026-12-18T14:30:00Z
        assertEquals(1_797_604_200_000L, Xmltv.parseTime("20261218143000 +0000"))
        // +0530 is 5.5 hours ahead of UTC, so the same wall time is earlier in UTC.
        assertEquals(1_797_604_200_000L - 19_800_000L, Xmltv.parseTime("20261218143000 +0530"))
        assertEquals(0L, Xmltv.parseTime("19700101000000 +0000"))
    }

    @Test
    fun programmesMapToAppChannelsAndSort() {
        val xml = """<?xml version="1.0"?>
<!DOCTYPE tv SYSTEM "xmltv.dtd">
<tv>
  <programme channel="a.in" start="20261218150000 +0000" stop="20261218160000 +0000"><title>Later</title></programme>
  <programme channel="a.in" start="20261218140000 +0000" stop="20261218150000 +0000"><title>First</title><desc>D</desc></programme>
  <programme channel="skip.me" start="20261218140000 +0000" stop="20261218150000 +0000"><title>X</title></programme>
</tv>"""
        val out = Xmltv.parseProgrammes(xml) { if (it == "a.in") listOf("m3u:x:a.in") else emptyList() }
        assertEquals(1, out.size)
        val list = out.getValue("m3u:x:a.in")
        assertEquals("First", list[0].title)
        assertEquals("D", list[0].description)
        assertEquals("Later", list[1].title)
    }

    @Test
    fun matchingSeesDisplayNamesAndTrimsWindow() {
        val xml = """<tv>
  <channel id="9"><display-name>Zee News HD</display-name><icon src="x.png"/></channel>
  <channel id="10"><display-name>Unknown</display-name></channel>
  <programme channel="9" start="20261218140000 +0000" stop="20261218150000 +0000"><title lang="en">In &amp; Out</title><sub-title>s</sub-title></programme>
  <programme channel="9" start="20200101000000 +0000" stop="20200101010000 +0000"><title>Old</title></programme>
  <programme channel="10" start="20261218140000 +0000" stop="20261218150000 +0000"><title>X</title></programme>
</tv>"""
        val from = Xmltv.parseTime("20261201000000 +0000")!!
        val to = Xmltv.parseTime("20270101000000 +0000")!!
        val out = Xmltv.parseProgrammesMatching(xml, { _, names ->
            if ("Zee News HD" in names) listOf("iptv:ZeeNews.in") else emptyList()
        }, from, to)
        assertEquals(1, out.size)
        assertEquals(1, out.getValue("iptv:ZeeNews.in").size)
        assertEquals("In & Out", out.getValue("iptv:ZeeNews.in")[0].title)
    }

    @Test
    fun readerHandlesCdataCommentsAndEntities() {
        val xml = """<tv><!-- note --><programme channel="a" start="20261218140000 +0000" stop="20261218150000 +0000">""" +
            """<title><![CDATA[A < B]]></title><desc>caf&#233; &#x41;</desc></programme></tv>"""
        val p = Xmltv.parseProgrammes(xml) { listOf(it) }.getValue("a")[0]
        assertEquals("A < B", p.title)
        assertEquals("café A", p.description)
    }

    @Test
    fun missingTitleBecomesLiveBroadcast() {
        val xml = """<tv><programme channel="a" start="20261218140000 +0000" stop="20261218150000 +0000"/></tv>"""
        assertEquals("Live Broadcast", Xmltv.parseProgrammes(xml) { listOf(it) }.getValue("a")[0].title)
    }
}
