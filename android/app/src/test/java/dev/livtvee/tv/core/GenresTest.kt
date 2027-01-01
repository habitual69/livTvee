package dev.livtvee.tv.core

import dev.livtvee.tv.app.homeCountryOf
import org.junit.Assert.assertEquals
import org.junit.Test

class GenresTest {
    @Test
    fun sourceCategoriesMapOntoOneSet() {
        assertEquals("Entertainment", Genres.of("Entertainment")) // JioTV
        assertEquals("Devotional", Genres.of("Religious")) // iptv-org
        assertEquals("Infotainment", Genres.of("Documentary"))
        assertEquals("Kids", Genres.of("Kids & Family")) // Samsung TV+
        assertEquals("Movies", Genres.of("Movies"))
        assertEquals(null, Genres.of("Undefined"))
    }

    @Test
    fun chosenGenresComeFirstInPickedOrder() {
        val order = Genres.ordered(listOf("Sports", "News"))
        assertEquals(listOf("Sports", "News", "Entertainment", "Movies"), order.take(4))
        assertEquals(Genres.all.size, order.size)
    }

    private fun ch(id: String, provider: Provider, lang: String = "", langs: List<String> = emptyList()) =
        Channel(id = id, rawId = id, provider = provider, name = id, regionOrLang = lang, languages = langs)

    @Test
    fun languagesNarrowJioTvAndFreeChannelsOnly() {
        val all = listOf(
            ch("j1", Provider.JioTv, lang = "Tamil"),
            ch("j2", Provider.JioTv, lang = "Hindi"),
            ch("f1", Provider.Iptv, langs = listOf("Tamil")),
            ch("f2", Provider.Iptv, langs = listOf("Spanish")),
            ch("f3", Provider.Iptv),
            ch("s1", Provider.SamsungTvPlus),
        )
        assertEquals(listOf("j1", "f1", "s1"), Genres.inLanguages(all, listOf("Tamil")).map { it.id })
        assertEquals(all, Genres.inLanguages(all, emptyList()))
        // No free channel in the language at all: keep the free channels rather than none.
        assertEquals(listOf("f1", "f2", "f3"), Genres.inLanguages(all, listOf("Odia")).filter { it.provider == Provider.Iptv }.map { it.id })
    }

    @Test
    fun anIndianTimeZoneMeansIndia() {
        assertEquals("IN", homeCountryOf("US", "Asia/Kolkata"))
        assertEquals("IN", homeCountryOf("", "Asia/Calcutta"))
        assertEquals("GB", homeCountryOf("gb", "Europe/London"))
    }
}

class SamsungRegionsTest {
    private fun ch(id: String, region: String) = Channel(id = id, rawId = id, provider = Provider.SamsungTvPlus, name = id, regionOrLang = region)

    @Test
    fun onlyTheChosenRegionsHomeFirstEachOnce() {
        val all = listOf(ch("a", "US"), ch("b", "IN"), ch("a", "IN"), ch("c", "NZ"))
        assertEquals(listOf("b", "a"), dev.livtvee.tv.app.samsungInRegions(all, listOf("in"), "IN").map { it.id })
        assertEquals(listOf("b", "a", "c"), dev.livtvee.tv.app.samsungInRegions(all, listOf("all"), "IN").map { it.id })
        assertEquals(listOf("a", "b", "c"), dev.livtvee.tv.app.samsungInRegions(all, emptyList(), "GB").map { it.id })
    }
}
