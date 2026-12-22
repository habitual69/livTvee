package dev.livtvee.tv.core

import java.io.Reader
import java.io.StringReader

/** XMLTV guide parsing shared by Samsung TV+ and IPTV, ported from `src/xmltv.rs`. */
object Xmltv {
    /** `20261218143000 +0000` or `20261218143000+0530` → epoch ms. */
    fun parseTime(raw: String): Long? {
        val s = raw.trim()
        if (s.length < 14 || !s.substring(0, 14).all(Char::isDigit)) return null
        val tz = s.substring(14).trim()
        if (tz.length != 5 || (tz[0] != '+' && tz[0] != '-') || !tz.substring(1).all(Char::isDigit)) return null
        val year = s.substring(0, 4).toInt()
        val month = s.substring(4, 6).toInt()
        val day = s.substring(6, 8).toInt()
        val hour = s.substring(8, 10).toInt()
        val minute = s.substring(10, 12).toInt()
        val second = s.substring(12, 14).toInt()
        if (month !in 1..12 || day !in 1..31 || hour > 23 || minute > 59 || second > 60) return null
        val offsetMin = (tz.substring(1, 3).toInt() * 60 + tz.substring(3, 5).toInt()) * (if (tz[0] == '-') -1 else 1)
        val days = daysFromCivil(year, month, day)
        val utcSeconds = days * 86_400L + hour * 3600L + minute * 60L + second - offsetMin * 60L
        return utcSeconds * 1000
    }

    /** Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm). */
    private fun daysFromCivil(y0: Int, m: Int, d: Int): Long {
        val y = if (m <= 2) y0 - 1 else y0
        val era = (if (y >= 0) y else y - 399) / 400
        val yoe = y - era * 400
        val doy = (153 * (if (m > 2) m - 3 else m + 9) + 2) / 5 + d - 1
        val doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146_097L + doe - 719_468L
    }

    fun parseProgrammes(xml: String, mapChannel: (String) -> List<String>): Map<String, List<EpgProgram>> =
        parseProgrammes(StringReader(xml), Long.MIN_VALUE, Long.MAX_VALUE, mapChannel)

    /**
     * Every `<programme>` in an XMLTV document. [mapChannel] turns the XMLTV `channel` attribute
     * into the app channel ids that get the programme (none to skip it). Lists come back sorted.
     */
    fun parseProgrammes(
        xml: Reader,
        keepFromMs: Long = Long.MIN_VALUE,
        keepToMs: Long = Long.MAX_VALUE,
        mapChannel: (String) -> List<String>,
    ): Map<String, List<EpgProgram>> =
        parse(xml, { id, _ -> mapChannel(id) }, usesChannelElements = false, keepFromMs, keepToMs)

    fun parseProgrammesMatching(
        xml: String,
        resolve: (id: String, names: List<String>) -> List<String>,
        keepFromMs: Long,
        keepToMs: Long,
    ) = parseProgrammesMatching(StringReader(xml), resolve, keepFromMs, keepToMs)

    /**
     * Like [parseProgrammes], but the mapping also sees each guide channel's display names (from
     * its `<channel>` element, which XMLTV puts before the programmes). Programmes outside
     * `[keepFromMs, keepToMs)` are dropped to save memory.
     */
    fun parseProgrammesMatching(
        xml: Reader,
        resolve: (id: String, names: List<String>) -> List<String>,
        keepFromMs: Long,
        keepToMs: Long,
    ): Map<String, List<EpgProgram>> = parse(xml, resolve, usesChannelElements = true, keepFromMs, keepToMs)

    private fun parse(
        input: Reader,
        resolve: (String, List<String>) -> List<String>,
        usesChannelElements: Boolean,
        keepFromMs: Long,
        keepToMs: Long,
    ): Map<String, List<EpgProgram>> {
        val r = XmlReader(input)
        val targets = HashMap<String, List<String>>()
        val byChannel = HashMap<String, MutableList<EpgProgram>>()
        while (r.next() != XmlReader.Event.EOF) {
            if (r.event != XmlReader.Event.START) continue
            when (r.name) {
                "channel" -> {
                    if (!usesChannelElements) {
                        r.skipElement()
                        continue
                    }
                    val id = r.attributes["id"]
                    val names = ArrayList<String>()
                    var depth = 1
                    while (depth > 0) {
                        when (r.next()) {
                            XmlReader.Event.START ->
                                if (r.name == "display-name") {
                                    r.readElementText().trim().takeIf { it.isNotEmpty() }?.let(names::add)
                                } else {
                                    depth++
                                }
                            XmlReader.Event.END -> depth--
                            XmlReader.Event.EOF -> depth = 0
                            XmlReader.Event.TEXT -> {}
                        }
                    }
                    if (id != null) {
                        val ids = resolve(id, names)
                        if (ids.isNotEmpty()) targets[id] = ids
                    }
                }
                "programme" -> {
                    val ch = r.attributes["channel"]
                    val start = r.attributes["start"]?.let(::parseTime)
                    val stop = r.attributes["stop"]?.let(::parseTime)
                    val ids = when {
                        ch == null -> emptyList()
                        usesChannelElements -> targets[ch].orEmpty()
                        else -> targets.getOrPut(ch) { resolve(ch, emptyList()) }
                    }
                    if (ids.isEmpty() || start == null || stop == null || stop <= keepFromMs || start >= keepToMs) {
                        r.skipElement()
                        continue
                    }
                    var title: String? = null
                    var desc: String? = null
                    var depth = 1
                    while (depth > 0) {
                        when (r.next()) {
                            XmlReader.Event.START -> when (r.name) {
                                "title" -> r.readElementText().let { if (title == null) title = it }
                                "desc" -> r.readElementText().let { if (desc == null) desc = it }
                                else -> depth++
                            }
                            XmlReader.Event.END -> depth--
                            XmlReader.Event.EOF -> depth = 0
                            XmlReader.Event.TEXT -> {}
                        }
                    }
                    for (id in ids) {
                        byChannel.getOrPut(id) { ArrayList() }.add(
                            EpgProgram(
                                channelId = id,
                                title = title ?: "Live Broadcast",
                                description = desc.orEmpty(),
                                startMs = start,
                                endMs = stop,
                            ),
                        )
                    }
                }
            }
        }
        return byChannel.mapValues { (_, v) -> v.sortedBy { it.startMs } }
    }
}
