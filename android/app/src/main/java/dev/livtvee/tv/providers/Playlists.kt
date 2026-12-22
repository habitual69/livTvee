package dev.livtvee.tv.providers

import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.Header
import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Xmltv
import dev.livtvee.tv.core.fnvHex
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.URLDecoder

/** The user's own M3U playlists, ported from the M3U half of `src/iptv.rs`. */
object Playlists {
    data class ParsedM3u(
        val channels: List<Channel>,
        /** Guide URL from the `#EXTM3U url-tvg="…"` header, if any. */
        val tvgUrl: String?,
    )

    /** A short id for a playlist, used in its channels' ids. */
    fun slug(name: String, idx: Int): String {
        val s = name.filter { it.isLetterOrDigit() && it.code < 128 }.lowercase().take(24)
        return s.ifEmpty { "pl$idx" }
    }

    /** `key="value"` pairs from an `#EXTINF` / `#EXTM3U` line (keys lower-cased). */
    internal fun parseAttrs(s: String): Map<String, String> {
        val out = HashMap<String, String>()
        var i = 0
        fun keyChar(c: Char) = (c.isLetterOrDigit() && c.code < 128) || c == '-' || c == '_'
        while (i < s.length) {
            val start = i
            while (i < s.length && keyChar(s[i])) i++
            if (i > start && i + 1 < s.length && s[i] == '=' && s[i + 1] == '"') {
                val key = s.substring(start, i).lowercase()
                val vStart = i + 2
                val vEnd = s.indexOf('"', vStart).let { if (it < 0) s.length else it }
                out[key] = s.substring(vStart, vEnd)
                i = vEnd + 1
            } else {
                i = maxOf(i, start + 1)
            }
        }
        return out
    }

    /** The title follows the first comma that is not inside quotes. */
    internal fun splitExtinf(body: String): Pair<String, String> {
        var inQuotes = false
        for ((i, c) in body.withIndex()) {
            if (c == '"') inQuotes = !inQuotes
            if (c == ',' && !inQuotes) return body.substring(0, i) to body.substring(i + 1).trim()
        }
        return body to ""
    }

    fun parseM3u(text: String, slug: String, playlistName: String): ParsedM3u {
        val channels = ArrayList<Channel>()
        var tvgUrl: String? = null
        val seen = HashMap<String, Int>()
        var attrs: Map<String, String> = emptyMap()
        var title = ""
        var extGroup: String? = null
        var headers = ArrayList<Header>()
        var inEntry = false

        for (raw in text.lineSequence()) {
            val line = raw.trim().trimStart('\uFEFF')
            if (line.isEmpty()) continue
            when {
                line.startsWith("#EXTM3U") -> {
                    val a = parseAttrs(line.removePrefix("#EXTM3U"))
                    tvgUrl = (a["url-tvg"] ?: a["x-tvg-url"])?.split(',')?.first()?.trim()?.takeIf { it.isNotEmpty() }
                }
                line.startsWith("#EXTINF:") -> {
                    val (attrPart, t) = splitExtinf(line.removePrefix("#EXTINF:"))
                    attrs = parseAttrs(attrPart)
                    title = t
                    extGroup = null
                    headers = ArrayList()
                    inEntry = true
                }
                line.startsWith("#EXTGRP:") -> extGroup = line.removePrefix("#EXTGRP:").trim()
                line.startsWith("#EXTVLCOPT:") -> {
                    val opt = line.removePrefix("#EXTVLCOPT:")
                    val eq = opt.indexOf('=')
                    if (eq > 0) {
                        val v = opt.substring(eq + 1).trim()
                        when (opt.substring(0, eq).trim().lowercase()) {
                            "http-referrer", "http-referer" -> headers.add(Header("Referer", v))
                            "http-user-agent" -> headers.add(Header("User-Agent", v))
                        }
                    }
                }
                line.startsWith("#") -> {}
                inEntry -> {
                    inEntry = false
                    // Kodi style: url|Referer=…&User-Agent=…
                    val pipe = line.indexOf('|')
                    val url = if (pipe >= 0) line.substring(0, pipe).trim() else line
                    if (pipe >= 0) {
                        for (pair in line.substring(pipe + 1).split('&')) {
                            val eq = pair.indexOf('=')
                            if (eq < 0) continue
                            val rawV = pair.substring(eq + 1)
                            val v = runCatching { URLDecoder.decode(rawV.replace("+", "%2B"), "UTF-8") }.getOrDefault(rawV)
                            when (pair.substring(0, eq).trim().lowercase()) {
                                "referer", "referrer" -> headers.add(Header("Referer", v))
                                "user-agent" -> headers.add(Header("User-Agent", v))
                            }
                        }
                    }
                    val tvgId = attrs["tvg-id"]?.takeIf { it.isNotBlank() }
                    val name = title.ifEmpty { attrs["tvg-name"] ?: url }
                    val baseKey = tvgId ?: fnvHex(url)
                    val n = (seen[baseKey] ?: 0) + 1
                    seen[baseKey] = n
                    val key = if (n == 1) baseKey else "$baseKey#$n"
                    val group = attrs["group-title"]?.takeIf { it.isNotBlank() } ?: extGroup ?: playlistName
                    val upper = name.uppercase()
                    channels.add(
                        Channel(
                            id = "m3u:$slug:$key",
                            rawId = tvgId.orEmpty(),
                            provider = Provider.Iptv,
                            name = name,
                            description = "From your playlist \"$playlistName\"",
                            logoUrl = attrs["tvg-logo"].orEmpty(),
                            group = group,
                            // Country when the playlist gives one, else the playlist name, so the
                            // region filter doubles as a playlist filter.
                            regionOrLang = attrs["tvg-country"]?.split(',', ';')?.first()?.trim()?.uppercase()
                                ?.takeIf { it.length == 2 } ?: playlistName,
                            channelNo = attrs["tvg-chno"]?.trim()?.toIntOrNull(),
                            isHd = " HD" in upper || upper.endsWith("HD") || "1080" in upper,
                            streamUrl = url,
                            httpHeaders = headers,
                        ),
                    )
                    headers = ArrayList()
                }
            }
        }
        return ParsedM3u(channels, tvgUrl)
    }

    /** Attach an XMLTV guide to the playlist channels whose `tvg-id` it lists. */
    suspend fun fetchPlaylistEpg(url: String, channels: List<Channel>, cacheDir: java.io.File): Map<String, List<EpgProgram>> {
        val byTvg = HashMap<String, MutableList<String>>()
        for (ch in channels) if (ch.rawId.isNotEmpty()) byTvg.getOrPut(ch.rawId.lowercase()) { ArrayList() }.add(ch.id)
        if (byTvg.isEmpty()) return emptyMap()
        val reader = Http.openSource(url, java.io.File(cacheDir, "playlist-guide-${dev.livtvee.tv.core.fnvHex(url)}.xml"), 6 * 3_600_000L)
        val now = System.currentTimeMillis()
        return withContext(Dispatchers.IO) {
            reader.use { Xmltv.parseProgrammes(it, now - 6 * 3_600_000L, now + 3 * 86_400_000L) { id -> byTvg[id.lowercase()].orEmpty() } }
        }
    }
}
