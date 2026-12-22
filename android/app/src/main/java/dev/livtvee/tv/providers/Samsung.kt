package dev.livtvee.tv.providers

import dev.livtvee.tv.core.AppJson
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Xmltv
import dev.livtvee.tv.core.looseLong
import dev.livtvee.tv.core.looseString
import dev.livtvee.tv.core.maybeGunzip
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

/** Samsung TV Plus catalogue and guide, ported from `src/samsung.rs`. */
object Samsung {
    private val CHANNELS_URLS = listOf(
        "https://i.mjh.nz/SamsungTVPlus/.channels.json.gz",
        "https://raw.githubusercontent.com/matthuisman/i.mjh.nz/master/SamsungTVPlus/.channels.json.gz",
    )
    private val EPG_URLS = listOf(
        "https://i.mjh.nz/SamsungTVPlus/{region}.xml.gz",
        "https://raw.githubusercontent.com/matthuisman/i.mjh.nz/master/SamsungTVPlus/{region}.xml.gz",
    )
    private const val DEFAULT_SLUG = "stvp-{id}"
    private val ACCEPT = mapOf("Accept" to "application/gzip, application/octet-stream, */*")

    /** Default User-Agent for Samsung streams when the catalogue's headers name none. */
    const val DEFAULT_STREAM_UA = "okhttp/4.12.0"

    data class Catalog(
        val channels: List<Channel>,
        val regions: List<Pair<String, String>>,
        val inlineEpg: Map<String, List<EpgProgram>>,
        /** Headers every Samsung stream request needs (from the catalogue). */
        val headers: Map<String, String>,
    )

    private suspend fun fetchWithFallback(urls: List<String>, label: String): ByteArray {
        var last: Exception = IllegalStateException("$label: no URL")
        for (url in urls) {
            try {
                return maybeGunzip(Http.getBytes(url, ACCEPT))
            } catch (e: Exception) {
                last = e
            }
        }
        throw IllegalStateException("$label: ${Http.describe(last)}", last)
    }

    suspend fun fetchChannels(): Catalog {
        val raw = fetchWithFallback(CHANNELS_URLS, "Samsung TV+")
        return withContext(Dispatchers.Default) { parseCatalog(raw.decodeToString()) }
    }

    private fun msFromSecondsOrMs(v: Long) = if (v < 100_000_000_000L) v * 1000 else v

    internal fun parseCatalog(json: String): Catalog {
        val root = AppJson.parseToJsonElement(json).jsonObject
        // Current format: {slug, headers, regions{...}}; older files are just the regions map.
        val hasRegions = root["regions"] is JsonObject
        val slug = root["slug"].looseString()?.takeIf { it.isNotBlank() } ?: DEFAULT_SLUG
        val headers = (root["headers"] as? JsonObject)?.mapNotNull { (k, v) -> v.looseString()?.let { k to it } }?.toMap()
            ?: emptyMap()
        val regionsMap: Map<String, JsonElement> = if (hasRegions) root["regions"]!!.jsonObject else root.filterValues { it is JsonObject }

        val regions = ArrayList<Pair<String, String>>()
        val channels = ArrayList<Channel>()
        val inlineEpg = HashMap<String, List<EpgProgram>>()
        for ((code, regionEl) in regionsMap) {
            val region = regionEl as? JsonObject ?: continue
            if (!hasRegions && region["channels"] !is JsonObject) continue
            regions += code to (region["name"].looseString()?.takeIf { it.isNotBlank() } ?: code.uppercase())
            val chMap = region["channels"] as? JsonObject ?: continue
            for ((key, chEl) in chMap) {
                val ch = chEl as? JsonObject ?: continue
                val name = ch["name"].looseString() ?: key
                val licenseUrl = ch["license_url"].looseString()?.takeIf { it.isNotBlank() }
                val fullId = "sam:$key"
                (ch["programs"] as? JsonArray)?.let { progs ->
                    val starts = progs.mapNotNull { p ->
                        val arr = p as? JsonArray ?: return@mapNotNull null
                        val s = arr.getOrNull(0).looseLong() ?: return@mapNotNull null
                        msFromSecondsOrMs(s) to (arr.getOrNull(1).looseString() ?: "")
                    }
                    if (starts.isNotEmpty()) {
                        inlineEpg[fullId] = starts.mapIndexed { i, (start, title) ->
                            EpgProgram(
                                channelId = fullId,
                                title = title,
                                startMs = start,
                                endMs = starts.getOrNull(i + 1)?.first ?: (start + 3_600_000),
                            )
                        }
                    }
                }
                channels += Channel(
                    id = fullId,
                    rawId = key,
                    provider = Provider.SamsungTvPlus,
                    name = name,
                    description = ch["description"].looseString().orEmpty().trim(),
                    logoUrl = ch["logo"].looseString().orEmpty(),
                    group = ch["group"].looseString() ?: "General",
                    regionOrLang = code.uppercase(),
                    channelNo = ch["chno"].looseLong()?.toInt(),
                    isHd = "HD" in name.uppercase(),
                    isDrm = licenseUrl != null,
                    streamUrl = ch["url"].looseString()?.takeIf { it.isNotBlank() }
                        ?: "https://jmp2.uk/${slug.replace("{id}", key)}",
                    licenseUrl = licenseUrl,
                )
            }
        }
        regions.sortBy { it.second }
        channels.sortWith(compareBy<Channel>({ it.channelNo ?: Int.MAX_VALUE }, { it.name.lowercase() }))
        return Catalog(channels, regions, inlineEpg, headers)
    }

    /** Guide for [region], keeping programmes from 6 h ago to 2 days ahead. Streamed through [cacheDir]. */
    suspend fun fetchEpg(
        cacheDir: java.io.File,
        region: String = "all",
        nowMs: Long = System.currentTimeMillis(),
    ): Map<String, List<EpgProgram>> {
        val r = region.trim().ifEmpty { "all" }.lowercase()
        val file = java.io.File(cacheDir, "samsung-$r.xml.gz")
        var last: Exception? = null
        for (url in EPG_URLS.map { it.replace("{region}", r) }) {
            try {
                Http.downloadTo(url, file, headers = ACCEPT)
                last = null
                break
            } catch (e: Exception) {
                last = e
            }
        }
        if (last != null && !file.exists()) throw IllegalStateException("Samsung guide: ${Http.describe(last)}", last)
        return withContext(Dispatchers.IO) {
            dev.livtvee.tv.core.openMaybeGzip(file).use { reader ->
                Xmltv.parseProgrammes(reader, nowMs - 6 * 3_600_000L, nowMs + 2 * 86_400_000L) { listOf("sam:$it") }
            }
        }
    }

    /** Request headers for a Samsung stream: the catalogue's, plus a default User-Agent. */
    fun streamHeaders(catalogHeaders: Map<String, String>): Map<String, String> =
        if (catalogHeaders.keys.any { it.equals("User-Agent", ignoreCase = true) }) {
            catalogHeaders
        } else {
            catalogHeaders + ("User-Agent" to DEFAULT_STREAM_UA)
        }
}
