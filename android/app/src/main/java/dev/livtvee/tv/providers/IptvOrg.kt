package dev.livtvee.tv.providers

import dev.livtvee.tv.core.AppJson
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.CustomPlaylist
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Header
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Xmltv
import dev.livtvee.tv.core.fnvHex
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import java.io.File

/**
 * Free IPTV: the iptv-org public catalogue plus the user's playlists, ported from `src/iptv.rs`.
 * Guides for iptv-org channels come from epgshare01, matched by id and name.
 */
object IptvOrg {
    private const val API = "https://iptv-org.github.io/api"
    private const val EPGSHARE_BASE = "https://epgshare01.online/epgshare01/"
    private const val CACHE_TTL_MS = 24L * 60 * 60 * 1000
    private const val GUIDE_TTL_MS = 12L * 60 * 60 * 1000
    private const val MAX_GUIDE_FILES_PER_COUNTRY = 3
    private const val MAX_GUIDE_DOWNLOAD_BYTES = 25L * 1024 * 1024

    data class Request(
        val orgEnabled: Boolean,
        /** Upper-case ISO country codes; empty = every country. */
        val countries: List<String>,
        val hideNsfw: Boolean,
        val playlists: List<CustomPlaylist>,
        val cacheDir: File,
    )

    /** One iptv-org channel as the guide matcher sees it. */
    data class GuideIndexEntry(val appId: String, val orgId: String, val country: String, val names: List<String>)

    data class Catalog(
        val channels: List<Channel> = emptyList(),
        /** Every iptv-org country with at least one stream: (code, name), sorted by name. */
        val countries: List<Pair<String, String>> = emptyList(),
        /** Guide data from the playlists' own XMLTV feeds. */
        val epg: Map<String, List<EpgProgram>> = emptyMap(),
        /** Sources that failed; the rest still load. */
        val warnings: List<String> = emptyList(),
        val guideIndex: List<GuideIndexEntry> = emptyList(),
    )

    @Serializable
    internal data class OrgChannel(
        val id: String,
        val name: String,
        val country: String? = null,
        val categories: List<String> = emptyList(),
        val is_nsfw: Boolean = false,
        val closed: String? = null,
        val network: String? = null,
        val alt_names: List<String> = emptyList(),
    )

    @Serializable
    internal data class OrgStream(
        val channel: String? = null,
        val title: String? = null,
        val url: String,
        val quality: String? = null,
        val labels: List<String> = emptyList(),
        val user_agent: String? = null,
        val referrer: String? = null,
    )

    @Serializable
    internal data class OrgLogo(val channel: String, val feed: String? = null, val in_use: Boolean = true, val url: String)

    /** A channel's feed; only its languages (ISO 639-3) are read. */
    @Serializable
    internal data class OrgFeed(val channel: String, val languages: List<String> = emptyList())

    @Serializable
    internal data class OrgNamed(val id: String? = null, val code: String? = null, val name: String)

    suspend fun fetchCatalog(req: Request): Catalog {
        val channels = ArrayList<Channel>()
        val warnings = ArrayList<String>()
        val epg = HashMap<String, List<EpgProgram>>()
        var countries: List<Pair<String, String>> = emptyList()
        var index: List<GuideIndexEntry> = emptyList()

        if (req.orgEnabled) {
            try {
                val org = fetchOrg(req)
                channels += org.channels
                countries = org.countries
                index = org.guideIndex
            } catch (e: Exception) {
                warnings += "iptv-org: ${Http.describe(e)}"
            }
        }
        for ((idx, pl) in req.playlists.withIndex()) {
            if (!pl.enabled) continue
            val slug = Playlists.slug(pl.name, idx)
            val text = try {
                Http.loadBytes(pl.m3uUrl).toString(Charsets.UTF_8)
            } catch (e: Exception) {
                warnings += "${pl.name}: ${Http.describe(e)}"
                continue
            }
            val parsed = withContext(Dispatchers.Default) { Playlists.parseM3u(text, slug, pl.name) }
            if (parsed.channels.isEmpty()) {
                warnings += "${pl.name}: no channels found in the playlist"
                continue
            }
            val epgUrl = pl.epgUrl?.takeIf { it.isNotBlank() } ?: parsed.tvgUrl
            if (epgUrl != null) {
                try {
                    epg += Playlists.fetchPlaylistEpg(epgUrl, parsed.channels, File(req.cacheDir, "playlists"))
                } catch (e: Exception) {
                    warnings += "${pl.name} guide: ${Http.describe(e)}"
                }
            }
            channels += parsed.channels
        }
        return Catalog(channels, countries, epg, warnings, index)
    }

    private suspend fun fetchOrg(req: Request): Catalog {
        val dir = File(req.cacheDir, "iptv-org")
        suspend fun json(name: String) = Http.cachedDownload(File(dir, "$name.json"), "$API/$name.json", CACHE_TTL_MS)
        val channels = json("channels")
        val streams = json("streams")
        // Logos, countries and categories only decorate the list: carry on without them.
        val logos = runCatching { json("logos") }.getOrDefault("[]".toByteArray())
        val countries = runCatching { json("countries") }.getOrDefault("[]".toByteArray())
        val categories = runCatching { json("categories") }.getOrDefault("[]".toByteArray())
        val feeds = runCatching { json("feeds") }.getOrDefault("[]".toByteArray())
        return withContext(Dispatchers.Default) {
            buildOrgCatalog(channels, streams, logos, countries, categories, req.countries, req.hideNsfw, feeds)
        }
    }

    /** iptv-org's ISO 639-3 codes for the languages JioTV lists, under JioTV's names. */
    internal val LANGUAGE_NAMES = mapOf(
        "hin" to "Hindi", "mar" to "Marathi", "pan" to "Punjabi", "urd" to "Urdu", "ben" to "Bengali",
        "eng" to "English", "mal" to "Malayalam", "tam" to "Tamil", "guj" to "Gujarati", "ori" to "Odia",
        "ory" to "Odia", "tel" to "Telugu", "bho" to "Bhojpuri", "kan" to "Kannada", "asm" to "Assamese",
        "nep" to "Nepali", "fra" to "French",
    )

    /** Vertical resolution from a quality label such as "1080p" or "576i". */
    internal fun qualityHeight(q: String?): Int = q?.trimEnd { it.isLetter() }?.toIntOrNull() ?: 0

    /** HLS first, then not geo-blocked, then higher resolution. */
    private fun streamRank(s: OrgStream): Triple<Boolean, Boolean, Int> {
        val hls = s.url.substringBefore('?').lowercase().endsWith(".m3u8")
        val geo = s.labels.any { it.equals("Geo-blocked", ignoreCase = true) }
        return Triple(hls, !geo, qualityHeight(s.quality))
    }

    private val rankOrder = compareBy<Triple<Boolean, Boolean, Int>>({ it.first }, { it.second }, { it.third })

    private fun streamHeaders(s: OrgStream): List<Header> = buildList {
        s.referrer?.trim()?.takeIf { it.isNotEmpty() }?.let { add(Header("Referer", it)) }
        s.user_agent?.trim()?.takeIf { it.isNotEmpty() }?.let { add(Header("User-Agent", it)) }
    }

    private fun titleCase(s: String) = s.replaceFirstChar { it.uppercase() }

    internal fun buildOrgCatalog(
        channelsJson: ByteArray,
        streamsJson: ByteArray,
        logosJson: ByteArray,
        countriesJson: ByteArray,
        categoriesJson: ByteArray,
        countriesFilter: List<String>,
        hideNsfw: Boolean,
        feedsJson: ByteArray = "[]".toByteArray(),
    ): Catalog {
        val channels = AppJson.decodeFromString(ListSerializer(OrgChannel.serializer()), channelsJson.decodeToString())
        val streams = AppJson.decodeFromString(ListSerializer(OrgStream.serializer()), streamsJson.decodeToString())
        val logos = runCatching {
            AppJson.decodeFromString(ListSerializer(OrgLogo.serializer()), logosJson.decodeToString())
        }.getOrDefault(emptyList())
        fun named(bytes: ByteArray) = runCatching {
            AppJson.decodeFromString(ListSerializer(OrgNamed.serializer()), bytes.decodeToString())
        }.getOrDefault(emptyList())
        val countryNames = named(countriesJson).associate { ((it.code ?: it.id).orEmpty()).uppercase() to it.name }
        val categoryNames = named(categoriesJson).associate { (it.id ?: it.code).orEmpty() to it.name }
        val languagesOf = HashMap<String, LinkedHashSet<String>>()
        runCatching { AppJson.decodeFromString(ListSerializer(OrgFeed.serializer()), feedsJson.decodeToString()) }.getOrDefault(emptyList())
            .forEach { f -> languagesOf.getOrPut(f.channel) { LinkedHashSet() }.addAll(f.languages.map { LANGUAGE_NAMES[it] ?: it }) }

        // Best stream per channel id; streams not linked to a channel are kept by title.
        val best = HashMap<String, OrgStream>()
        val unlinked = ArrayList<OrgStream>()
        for (s in streams) {
            val id = s.channel?.takeIf { it.isNotEmpty() }
            if (id != null) {
                val cur = best[id]
                if (cur == null || rankOrder.compare(streamRank(s), streamRank(cur)) > 0) best[id] = s
            } else if (!s.title.isNullOrBlank()) {
                unlinked += s
            }
        }

        // Prefer a logo that is in use, then the channel-wide one (no feed).
        val logoFor = HashMap<String, Pair<Int, String>>()
        for (l in logos) {
            val score = (if (l.in_use) 2 else 0) + (if (l.feed == null) 1 else 0)
            val cur = logoFor[l.channel]
            if (cur == null || score > cur.first) logoFor[l.channel] = score to l.url
        }

        fun wanted(cc: String) = countriesFilter.isEmpty() || countriesFilter.any { it.equals(cc, ignoreCase = true) }

        val available = HashMap<String, String>()
        val out = ArrayList<Channel>()
        val guideIndex = ArrayList<GuideIndexEntry>()
        for (ch in channels) {
            if (ch.closed != null || (hideNsfw && ch.is_nsfw)) continue
            val stream = best[ch.id] ?: continue
            val cc = ch.country.orEmpty().uppercase()
            if (cc.isNotEmpty()) available[cc] = countryNames[cc] ?: cc
            if (!wanted(cc)) continue
            val group = ch.categories.firstOrNull()?.let { categoryNames[it] ?: titleCase(it) } ?: "General"
            val notes = buildList {
                ch.network?.takeIf { it.isNotEmpty() }?.let(::add)
                addAll(stream.labels)
            }
            guideIndex += GuideIndexEntry("iptv:${ch.id}", ch.id, cc, listOf(ch.name) + ch.alt_names)
            out += Channel(
                id = "iptv:${ch.id}",
                rawId = ch.id,
                provider = Provider.Iptv,
                name = ch.name,
                description = notes.joinToString(" · "),
                logoUrl = logoFor[ch.id]?.second.orEmpty(),
                group = group,
                regionOrLang = cc,
                isHd = qualityHeight(stream.quality) >= 720,
                streamUrl = stream.url,
                httpHeaders = streamHeaders(stream),
                languages = languagesOf[ch.id]?.toList().orEmpty(),
            )
        }
        // Streams without a channel record have no country, so they only show for every country.
        if (countriesFilter.isEmpty()) {
            for (s in unlinked) {
                out += Channel(
                    id = "iptv:url-${fnvHex(s.url)}",
                    rawId = "",
                    provider = Provider.Iptv,
                    name = s.title.orEmpty(),
                    description = s.labels.joinToString(" · "),
                    group = "General",
                    isHd = qualityHeight(s.quality) >= 720,
                    streamUrl = s.url,
                    httpHeaders = streamHeaders(s),
                )
            }
        }
        out.sortBy { it.name.lowercase() }
        val countries = available.toList().sortedBy { it.second }
        return Catalog(channels = out, countries = countries, guideIndex = guideIndex)
    }

    // ---------------------------------------------------------------------------------------
    // TV guide for iptv-org channels
    // ---------------------------------------------------------------------------------------

    private val NOISE = setOf("hd", "sd", "uhd", "fhd", "4k", "tv", "channel", "ch")

    /** Normalise a channel name for matching: "Zee News HD" and "ZEE NEWS" both become "zeenews". */
    fun matchKey(name: String, country: String): String {
        val cc = country.lowercase()
        return name.lowercase().split(Regex("[^\\p{L}\\p{N}]+"))
            .filter { it.isNotEmpty() && it !in NOISE && it != cc }
            .joinToString("")
    }

    /** epgshare01 file names for a country, e.g. IN → [IN1, IN2, IN4]. GB is published as "UK". */
    internal fun epgshareFilesFor(listing: String, country: String): List<String> {
        val code = if (country.equals("GB", ignoreCase = true)) "UK" else country.uppercase()
        val prefix = "epg_ripper_$code"
        val files = ArrayList<String>()
        var i = listing.indexOf(prefix)
        while (i >= 0) {
            val rest = listing.substring(i + prefix.length)
            val theme = if (rest.startsWith("_")) rest.takeWhile { it == '_' || it in 'A'..'Z' } else ""
            val after = rest.substring(theme.length)
            val digits = after.takeWhile { it.isDigit() }
            if (digits.isNotEmpty() && after.substring(digits.length).startsWith(".xml.gz")) {
                val f = "$prefix$theme$digits.xml.gz"
                if (f !in files) files += f
            }
            i = listing.indexOf(prefix, i + 1)
        }
        // Plain country files first, then themed ones.
        return files.sortedWith(compareBy({ it.contains("${prefix}_") }, { it })).take(MAX_GUIDE_FILES_PER_COUNTRY)
    }

    data class GuideRequest(
        val auto: Boolean,
        val countries: List<String>,
        /** The user's own XMLTV URLs, matched against every iptv-org channel. */
        val extraUrls: List<String>,
        val cacheDir: File,
    )

    data class Guide(val epg: Map<String, List<EpgProgram>>, val warnings: List<String>)

    suspend fun fetchGuide(req: GuideRequest, index: List<GuideIndexEntry>, nowMs: Long = System.currentTimeMillis()): Guide {
        if (index.isEmpty()) return Guide(emptyMap(), emptyList())
        val dir = File(req.cacheDir, "iptv-org/guide")
        val warnings = ArrayList<String>()
        val epg = HashMap<String, List<EpgProgram>>()

        // (url, cache file name, country to match within; "" = any country)
        val sources = ArrayList<Triple<String, String, String>>()
        if (req.auto && req.countries.isNotEmpty()) {
            val listing = runCatching {
                Http.cachedDownload(File(dir, "epgshare01-index.html"), EPGSHARE_BASE, CACHE_TTL_MS).decodeToString()
            }.getOrDefault("")
            for (cc in req.countries) {
                val files = epgshareFilesFor(listing, cc).toMutableList()
                if (files.isEmpty() && listing.isEmpty()) files += "epg_ripper_${cc.uppercase()}1.xml.gz"
                for (f in files) sources += Triple("$EPGSHARE_BASE$f", f, cc.uppercase())
            }
        }
        req.extraUrls.withIndex().forEach { (i, raw) ->
            val url = raw.trim()
            if (url.isNotEmpty()) sources += Triple(url, "custom-$i-${fnvHex(url)}.xml", "")
        }

        val keepFrom = nowMs - 6 * 3_600_000L
        val keepTo = nowMs + 3 * 86_400_000L
        for ((url, file, country) in sources) {
            val isAuto = country.isNotEmpty()
            if (isAuto && !File(dir, file).exists()) {
                val size = Http.remoteSize(url)
                if (size != null && size > MAX_GUIDE_DOWNLOAD_BYTES) continue
            }
            val reader = try {
                Http.openSource(url, File(dir, file), GUIDE_TTL_MS)
            } catch (e: Exception) {
                warnings += "guide $file: ${Http.describe(e)}"
                continue
            }
            val entries = index.filter { country.isEmpty() || it.country == country }
            try {
                val map = withContext(Dispatchers.IO) { reader.use { matchGuide(it, entries, country, keepFrom, keepTo) } }
                // The first guide that has a channel wins.
                for ((k, v) in map) epg.putIfAbsent(k, v)
            } catch (e: Exception) {
                warnings += "guide $file: couldn't read it"
            }
        }
        return Guide(epg, warnings)
    }

    internal fun matchGuide(
        xml: java.io.Reader,
        entries: List<GuideIndexEntry>,
        country: String,
        keepFrom: Long,
        keepTo: Long,
    ): Map<String, List<EpgProgram>> {
        val byOrgId = entries.associate { it.orgId.lowercase() to it.appId }
        val byName = HashMap<String, MutableList<String>>()
        for (e in entries) for (n in e.names) {
            val k = matchKey(n, e.country)
            if (k.isNotEmpty()) byName.getOrPut(k) { ArrayList() }.let { if (e.appId !in it) it += e.appId }
        }
        return Xmltv.parseProgrammesMatching(xml, { id, names ->
            byOrgId[id.lowercase()]?.let { return@parseProgrammesMatching listOf(it) }
            val cc = if (country.isEmpty()) id.substringAfterLast('.') else country
            for (n in names) byName[matchKey(n, cc)]?.let { return@parseProgrammesMatching it }
            // Guide ids are often "Name.HD.in"-style: try the id's words as a name too.
            byName[matchKey(id.replace('.', ' '), cc)].orEmpty()
        }, keepFrom, keepTo)
    }
}
