package dev.livtvee.tv.providers

import dev.livtvee.tv.core.Header
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaylistsTest {
    @Test
    fun m3uParsesAttributesTitlesAndHeaders() {
        val text = "\uFEFF#EXTM3U url-tvg=\"https://epg.example/guide.xml.gz\"\n" +
            "#EXTINF:-1 tvg-id=\"news.in\" tvg-logo=\"https://l/n.png\" group-title=\"News\" tvg-chno=\"101\",News, Live HD\n" +
            "#EXTVLCOPT:http-referrer=https://ref.example/\n" +
            "#EXTVLCOPT:http-user-agent=TestUA/1.0\n" +
            "https://cdn.example/news.m3u8\n" +
            "#EXTINF:-1 tvg-name=\"Movies\",\n" +
            "#EXTGRP:Films\n" +
            "https://cdn.example/movies.m3u8|Referer=https%3A%2F%2Fm.example%2F&User-Agent=Kodi\n" +
            "#EXTINF:-1 tvg-id=\"news.in\",News backup\n" +
            "https://cdn.example/news2.m3u8\n"
        val p = Playlists.parseM3u(text, "my", "My list")
        assertEquals("https://epg.example/guide.xml.gz", p.tvgUrl)
        assertEquals(3, p.channels.size)

        val a = p.channels[0]
        assertEquals("News, Live HD", a.name)
        assertEquals("m3u:my:news.in", a.id)
        assertEquals("news.in", a.rawId)
        assertEquals("News", a.group)
        assertEquals(101, a.channelNo)
        assertEquals("https://l/n.png", a.logoUrl)
        assertTrue(a.isHd)
        assertEquals(listOf(Header("Referer", "https://ref.example/"), Header("User-Agent", "TestUA/1.0")), a.httpHeaders)

        val b = p.channels[1]
        assertEquals("Movies", b.name)
        assertEquals("Films", b.group)
        assertEquals("https://cdn.example/movies.m3u8", b.streamUrl)
        assertEquals(Header("Referer", "https://m.example/"), b.httpHeaders[0])
        assertEquals(Header("User-Agent", "Kodi"), b.httpHeaders[1])
        assertTrue(b.id.startsWith("m3u:my:"))

        // A duplicate tvg-id gets a distinct app id.
        assertEquals("m3u:my:news.in#2", p.channels[2].id)
        assertTrue(p.channels[2].httpHeaders.isEmpty())
    }

    @Test
    fun slugKeepsLettersAndDigits() {
        assertEquals("mylist2", Playlists.slug("My List #2!", 0))
        assertEquals("pl3", Playlists.slug("***", 3))
    }
}
