package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.AppJson
import dev.livtvee.tv.core.Channel
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.JioCredentials
import dev.livtvee.tv.core.Provider
import dev.livtvee.tv.core.Quality
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.FormBody
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.UUID

/** Stream URLs per quality from the playback API (`Bitrates` in jiotv.rs). */
data class Bitrates(
    val auto: String = "",
    val high: String = "",
    val medium: String = "",
    val low: String = "",
) {
    /** The URL for [quality], else the first of high, auto, medium, low that exists. */
    fun select(quality: Quality): String {
        val primary = when (quality) {
            Quality.Auto -> auto
            Quality.High -> high
            Quality.Medium -> medium
            Quality.Low -> low
        }
        if (primary.isNotEmpty()) return primary
        return listOf(high, auto, medium, low).firstOrNull { it.isNotEmpty() } ?: ""
    }

    internal fun map(f: (String) -> String) = Bitrates(f(auto), f(high), f(medium), f(low))
}

/** What the playback API returned for a channel (`JioLiveResult`). */
data class JioLiveResult(
    val hlsBitrates: Bitrates = Bitrates(),
    val resultUrl: String = "",
    val mpdBitrates: Bitrates = Bitrates(),
    val mpdResult: String = "",
    /** Widevine licence URL (with the hdnea token appended); empty when none. */
    val licenseUrl: String = "",
    val isDrm: Boolean = false,
    val algoName: String = "",
    /** The `__hdnea__` CDN token: send it as a cookie ([JioPlayback.cdnHeaders]). */
    val hdnea: String = "",
) {
    fun selectBestHls(quality: Quality): String {
        val chosen = hlsBitrates.select(quality)
        if (chosen.isNotEmpty()) return chosen
        if (resultUrl.lowercase().contains(".m3u8")) return resultUrl
        if (mpdResult.lowercase().contains(".m3u8")) return mpdResult
        return ""
    }

    fun selectBestMpd(quality: Quality): String {
        val chosen = mpdBitrates.select(quality)
        if (chosen.isNotEmpty()) return chosen
        if (mpdResult.isNotEmpty()) return mpdResult
        if (resultUrl.lowercase().contains(".mpd")) return resultUrl
        return ""
    }

    /**
     * Vistaar's `parsePlay` check: DRM streams, and `/Fallback/` or non-`/bpk-tv/` HLS paths when
     * a DASH/Widevine MPD exists.
     */
    fun shouldPreferDash(): Boolean {
        if (selectBestMpd(Quality.Auto).isEmpty()) return false
        if (isDrm) return true
        if (licenseUrl.isNotEmpty()) {
            val hls = selectBestHls(Quality.Auto)
            if (hls.isEmpty()) return true
            val path = hls.substringBefore('?')
            if (path.contains("/Fallback/") || !path.contains("/bpk-tv/")) return true
        }
        return false
    }

    /** The desktop player's choice: DASH + Widevine when preferred or when there is no HLS. */
    fun wantsDash(quality: Quality): Boolean =
        shouldPreferDash() || (selectBestHls(quality).isEmpty() && selectBestMpd(quality).isNotEmpty())
}

/**
 * JioTV catalogue, guide, playback and licence calls (`src/jiotv.rs`). Tokens come from [auth],
 * which refreshes them as needed.
 */
class JioApi(private val auth: JioAuth) {
    private val http get() = auth.http

    /**
     * The channel list: the signed-in list (when signed in) merged with the public one, hidden
     * channels dropped, sorted by channel number then name. Ids are `jio:<n>`.
     */
    suspend fun fetchChannels(): Result<List<Channel>> {
        auth.ensureFreshTokens()
        val creds = auth.credentials.value
        val merged = ArrayList<JsonObject>()
        val seen = HashSet<String>()
        var lastErr: String? = null
        fun addAll(list: List<JsonObject>) {
            for (item in list) {
                val id = JioJson.id(item["channel_id"])
                if (id.isNotEmpty() && seen.add(id)) merged += item
            }
        }

        if (creds.isLoggedIn) {
            suspend fun get(c: JioCredentials) =
                http.jioCall(request(JioConst.CHANNELS_AUTH_URL, JioPlayback.authHeaders(c)).get().build(), "JioTV channels")
            var resp = get(creds)
            val code = resp.getOrNull()?.code
            if ((code == 419 || code == 401) && auth.refreshAccessToken().isSuccess) {
                resp = get(auth.credentials.value)
            }
            resp.fold(
                onSuccess = { r ->
                    if (r.ok) {
                        parseChannelList(r.body)?.let(::addAll) ?: run { lastErr = "JioTV sent an unreadable channel list." }
                    } else {
                        lastErr = "JioTV channels: the server answered ${r.code}."
                    }
                },
                onFailure = { lastErr = it.message },
            )
        }

        val defHeaders = mapOf(
            "user-agent" to JioConst.USER_AGENT_OKHTTP,
            "accept" to "application/json",
            "devicetype" to "phone",
            "os" to "android",
            "appkey" to JioConst.APP_KEY,
            "lbcookie" to "1",
            "usertype" to "JIO",
        )
        http.jioCall(request(JioConst.CHANNELS_DEFAULT_URL, defHeaders).get().build(), "JioTV channels").fold(
            onSuccess = { r ->
                if (r.ok) {
                    parseChannelList(r.body)?.let(::addAll)
                        ?: run { if (lastErr == null) lastErr = "JioTV sent an unreadable channel list." }
                } else if (lastErr == null) {
                    lastErr = "JioTV channels: the server answered ${r.code}."
                }
            },
            onFailure = { if (lastErr == null) lastErr = it.message },
        )

        if (merged.isEmpty()) return Result.failure(JioException(lastErr ?: "JioTV returned no channels"))
        return Result.success(withContext(Dispatchers.Default) { buildChannels(merged) })
    }

    private suspend fun fetchEpgSingleOffset(rawChannelId: String, offset: Int): List<EpgProgram> {
        val headers = mapOf(
            "user-agent" to JioConst.USER_AGENT_OKHTTP,
            "accept" to "application/json",
            "devicetype" to "phone",
            "os" to "android",
            "appkey" to JioConst.APP_KEY,
            "lbcookie" to "1",
            "usertype" to JioConst.USER_GROUP,
        )
        for (tpl in listOf(JioConst.EPG_URL_PRIMARY, JioConst.EPG_URL_FALLBACK)) {
            val url = tpl.replace("{offset}", offset.toString()).replace("{channel_id}", rawChannelId)
            val r = http.jioCall(request(url, headers).get().build(), "JioTV guide").getOrNull() ?: continue
            if (!r.ok) continue
            val parsed = parseEpgJson(runCatching { JioJson.parse(r.body) }.getOrNull(), rawChannelId)
            if (parsed.isNotEmpty()) return parsed
        }
        return emptyList()
    }

    /**
     * The guide for [rawChannelId] on day [offset] (0 = today). JioTV's day index rolls over a few
     * hours after midnight IST, so when the list ends within an hour of now (or is empty) the next
     * day is merged in. Empty when JioTV has nothing; never fails.
     */
    suspend fun fetchEpg(rawChannelId: String, offset: Int = 0): List<EpgProgram> {
        val list = fetchEpgSingleOffset(rawChannelId, offset).toMutableList()
        val targetMs = auth.nowMs() + offset.toLong() * 86_400_000
        val maxEnd = list.maxOfOrNull { it.endMs } ?: 0
        if (list.isEmpty() || maxEnd < targetMs + 3_600_000) {
            for (p in fetchEpgSingleOffset(rawChannelId, offset + 1)) {
                if (list.none { it.startMs == p.startMs && it.endMs == p.endMs }) list += p
            }
        }
        list.sortBy { it.startMs }
        return list
    }

    /**
     * True once JioTV turned a channel down for the mobile request ("no eligible plans") and
     * served it for the subscriber request: a plan like JioFiber's that belongs to the
     * subscriber id. From then on this session asks the subscriber way first. Mobile-plan
     * accounts never get here, so their requests stay as they were.
     */
    @Volatile
    var subscriberMode: Boolean = false
        private set

    /** Live stream URLs for [rawChannelId] (e.g. "143"). Needs a signed-in [auth]. */
    suspend fun getLiveUrl(rawChannelId: String): Result<JioLiveResult> {
        val now = auth.nowMs()
        val srno = JioPlayback.utc("yyyyMMdd", now)
        // The request that works for JioTV mobile plans.
        val mobile = suspend {
            val form = listOf(
                "channel_id" to rawChannelId,
                "stream_type" to "Seek",
                "begin" to JioPlayback.utc("yyyyMMdd'T'HHmmss", now),
                "srno" to srno,
            )
            callPlaybackApi(rawChannelId, srno, form, subscriber = false)
        }
        // The JioTV player SDK's live request, naming the subscriber and the programme on now.
        // JioTV answers "no eligible plans" even for channels in the plan when the request names
        // no programme (programId 0), so the current one comes from the guide.
        val plan = suspend {
            val onNow = runCatching { fetchEpg(rawChannelId, 0) }.getOrNull()
                ?.firstOrNull { it.srno != null && it.isLiveAt(now) }
            callPlaybackApi(rawChannelId, "", planLiveForm(rawChannelId, onNow), subscriber = true)
        }
        val (first, second) = if (subscriberMode) plan to mobile else mobile to plan
        val r = first()
        if (!r.isNoEligiblePlan()) return r
        val r2 = second()
        if (r2.isSuccess) subscriberMode = !subscriberMode
        return if (r2.isSuccess) r2 else r
    }

    /** Catch-up stream for a past programme ([EpgProgram.srno], start and end in ms). */
    suspend fun getCatchupUrl(rawChannelId: String, srno: Long, beginMs: Long, endMs: Long): Result<JioLiveResult> {
        val s = srno.toString()
        val form = listOf(
            "stream_type" to "Catchup",
            "channel_id" to rawChannelId,
            "programId" to s,
            "showtime" to "000000",
            "srno" to s,
            "begin" to beginMs.toString(),
            "end" to endMs.toString(),
        )
        return callPlaybackApi(rawChannelId, s, form, subscriber = subscriberMode)
    }

    /** Live request of the JioTV player SDK for [program] (the one on now; null: none picked). */
    internal fun planLiveForm(rawChannelId: String, program: EpgProgram?): List<Pair<String, String>> {
        val srno = program?.srno ?: 0L
        val showtime = program?.showtime?.replace(":", "")?.takeIf { it.isNotEmpty() } ?: "000000"
        return listOf(
            "stream_type" to "Seek",
            "channel_id" to rawChannelId,
            "programId" to srno.toString(),
            "showtime" to showtime,
            "srno" to "20" + srno.toString().dropLast(6),
            "begin" to "",
            "end" to "",
        )
    }

    private fun Result<JioLiveResult>.isNoEligiblePlan(): Boolean =
        exceptionOrNull()?.message?.startsWith(SUBSCRIPTION_REQUIRED_MSG) == true

    private suspend fun callPlaybackApi(
        rawChannelId: String,
        srno: String,
        form: List<Pair<String, String>>,
        subscriber: Boolean,
    ): Result<JioLiveResult> {
        auth.ensureFreshTokens()
        val creds = auth.credentials.value
        if (!creds.isLoggedIn) return Result.failure(JioException("Please sign in to JioTV first."))

        suspend fun send(c: JioCredentials): Result<JioResponse> {
            val body = FormBody.Builder().apply { form.forEach { (k, v) -> add(k, v) } }.build()
            val headers = JioPlayback.playbackApiHeaders(c, rawChannelId, srno, UUID.randomUUID().toString(), subscriber)
            return http.jioCall(request(JioConst.PLAYBACK_URL, headers).post(body).build(), "Couldn't reach JioTV")
        }

        var resp = send(creds).getOrElse { return Result.failure(it) }
        if (resp.code == 419 || resp.code == 401) {
            if (auth.refreshAccessToken().isSuccess) {
                resp = send(auth.credentials.value).getOrElse { return Result.failure(it) }
            } else if (!auth.isLoggedIn) {
                return Result.failure(JioException(SESSION_ENDED_MSG))
            }
        }
        if (!resp.ok) return Result.failure(JioException(formatPlaybackApiError(resp.code, resp.body)))
        val v = runCatching { JioJson.parse(resp.body) }.getOrNull()
            ?: return Result.failure(JioException("JioTV sent an unreadable playback reply."))
        return Result.success(withHdnea(parseLiveUrlOutput(v)))
    }

    /**
     * Fetch a Widevine licence for [challenge] the way the proxy does: a HEAD on [mpdUrl] to
     * collect its cookies, then a POST with [JioPlayback.licenceHeaders], retried once after a
     * token refresh on 401/419. Returns the licence bytes; a non-2xx reply is a failure.
     */
    suspend fun requestLicence(
        licenceUrl: String,
        mpdUrl: String,
        rawChannelId: String,
        challenge: ByteArray,
        hdnea: String?,
    ): Result<ByteArray> {
        val tok = hdnea?.takeIf { it.isNotEmpty() } ?: extractHdnea(mpdUrl)
        var setCookies = emptyList<String>()
        if (mpdUrl.isNotEmpty()) {
            val h = buildMap {
                put("user-agent", JioConst.USER_AGENT_PLAYTV)
                if (!tok.isNullOrEmpty() && JioPlayback.isHeaderSafe(tok)) put("cookie", JioPlayback.hdneaCookie(tok))
            }
            setCookies = http.jioCall(request(mpdUrl, h).head().build(), "").getOrNull()?.setCookies.orEmpty()
        }
        val cookie = JioPlayback.licenceCookie(setCookies, tok)

        suspend fun post(c: JioCredentials): Result<Pair<Int, ByteArray>> = withContext(Dispatchers.IO) {
            val headers = JioPlayback.licenceHeaders(c, rawChannelId, cookie, auth.nowMs())
            val req = request(licenceUrl, headers).post(challenge.toRequestBody(null)).build()
            runCatching { http.newCall(req).execute().use { it.code to it.body.bytes() } }
                .recoverCatching { throw JioException("Couldn't reach JioTV's licence server.", it) }
        }

        var r = post(auth.credentials.value).getOrElse { return Result.failure(it) }
        if ((r.first == 401 || r.first == 419) && auth.refreshAccessToken().isSuccess) {
            post(auth.credentials.value).getOrNull()?.let { r = it }
        }
        if (r.first !in 200..299) {
            return Result.failure(JioException("JioTV's licence server turned this channel down (error ${r.first})."))
        }
        return Result.success(r.second)
    }

    internal companion object {
        /** The `result` array of a channel-list reply, or null when it isn't JSON. */
        fun parseChannelList(body: String): List<JsonObject>? {
            val root = runCatching { JioJson.parse(body) }.getOrNull() as? JsonObject ?: return null
            return (root["result"] as? JsonArray)?.mapNotNull { it as? JsonObject }.orEmpty()
        }

        fun buildChannels(raws: List<JsonObject>): List<Channel> {
            val out = ArrayList<Channel>(raws.size)
            for (raw in raws) {
                if (JioJson.bool(raw["isHidden"])) continue
                val rawId = JioJson.id(raw["channel_id"])
                if (rawId.isEmpty() || rawId == "0") continue
                val catId = JioJson.int(raw["channelCategoryId"]) ?: 0
                val langId = JioJson.int(raw["channelLanguageId"]) ?: 0
                val logoRel = JioJson.str(raw["logoUrl"]).orEmpty()
                val logoUrl = when {
                    logoRel.startsWith("http://") || logoRel.startsWith("https://") -> logoRel
                    logoRel.isNotEmpty() -> JioConst.LOGO_BASE_URL + logoRel
                    else -> ""
                }
                val premium = JioJson.str(raw["business_type"])?.trim()?.equals("premium", ignoreCase = true) == true
                val desc = (JioJson.str(raw["channel_desc"]) ?: JioJson.str(raw["description"]).orEmpty()).trim()
                out += Channel(
                    id = "jio:$rawId",
                    rawId = rawId,
                    provider = Provider.JioTv,
                    name = JioJson.str(raw["channel_name"]) ?: "Jio $rawId",
                    description = desc,
                    logoUrl = logoUrl,
                    group = JioConst.categoryName(catId),
                    regionOrLang = JioConst.languageName(langId),
                    categoryId = catId,
                    languageId = langId,
                    channelNo = JioJson.int(raw["channel_order"]),
                    isHd = JioJson.bool(raw["isHD"]),
                    isDrm = rawId in JioConst.DRM_CHANNEL_IDS,
                    requiresSubscription = premium,
                    isCatchupAvailable = JioJson.bool(raw["isCatchupAvailable"]),
                )
            }
            out.sortWith(compareBy<Channel> { it.channelNo ?: Int.MAX_VALUE }.thenBy { it.name.lowercase() })
            return out
        }

        fun parseEpgJson(v: JsonElement?, rawChannelId: String): List<EpgProgram> {
            val arr = (v as? JsonObject)?.get("epg") as? JsonArray ?: return emptyList()
            fun normalizeMs(x: Long) = if (x < 100_000_000_000L) x * 1000 else x
            val fullId = "jio:$rawChannelId"
            val list = ArrayList<EpgProgram>(arr.size)
            for (el in arr) {
                val item = el as? JsonObject ?: continue
                val startMs = JioJson.long(item["startEpoch"])?.let(::normalizeMs) ?: 0
                val endMs = JioJson.long(item["endEpoch"])?.let(::normalizeMs) ?: 0
                if (startMs <= 0 || endMs <= startMs) continue
                list += EpgProgram(
                    srno = JioJson.long(item["srno"]),
                    channelId = fullId,
                    title = JioJson.str(item["showname"])?.takeIf { it.isNotBlank() } ?: "Show",
                    description = JioJson.str(item["description"])?.trim()?.takeIf { it.isNotEmpty() }
                        ?: JioJson.str(item["episode_desc"])?.trim()?.takeIf { it.isNotEmpty() }
                        ?: "",
                    showtime = JioJson.str(item["showtime"]).orEmpty(),
                    startMs = startMs,
                    endMs = endMs,
                    isCatchupAvailable = JioJson.bool(item["isCatchupAvailable"]) ||
                        JioJson.bool(item["stbCatchupAvailable"]),
                )
            }
            list.sortBy { it.startMs }
            return list
        }

        private fun parseBitrates(v: JsonElement?): Bitrates {
            val o = v as? JsonObject ?: return Bitrates()
            return Bitrates(
                JioJson.str(o["auto"]).orEmpty(),
                JioJson.str(o["high"]).orEmpty(),
                JioJson.str(o["medium"]).orEmpty(),
                JioJson.str(o["low"]).orEmpty(),
            )
        }

        fun parseLiveUrlOutput(v: JsonElement): JioLiveResult {
            val root = v as? JsonObject ?: JsonObject(emptyMap())
            val mpd = root["mpd"] as? JsonObject
            var mpdBitrates = parseBitrates(mpd?.get("bitrates"))
            if (mpdBitrates.auto.isEmpty()) {
                val top = parseBitrates(mpd)
                mpdBitrates = Bitrates(
                    auto = top.auto.ifEmpty { mpdBitrates.auto },
                    high = mpdBitrates.high.ifEmpty { top.high },
                    medium = mpdBitrates.medium.ifEmpty { top.medium },
                    low = mpdBitrates.low.ifEmpty { top.low },
                )
            }
            val keyUrl = JioJson.str(root["keyUrl"]).orEmpty().trim()
            val mpdKey = JioJson.str(mpd?.get("key")).orEmpty().trim()
            return JioLiveResult(
                hlsBitrates = parseBitrates(root["bitrates"]),
                resultUrl = JioJson.str(root["result"]).orEmpty(),
                mpdBitrates = mpdBitrates,
                mpdResult = JioJson.str(mpd?.get("result")).orEmpty(),
                licenseUrl = keyUrl.ifEmpty { mpdKey },
                isDrm = (root["isDRM"] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull ?: false,
                algoName = JioJson.str(root["algoName"]).orEmpty(),
            )
        }

        /** Find the hdnea token (if the reply didn't name one) and append it to every URL. */
        fun withHdnea(parsed: JioLiveResult): JioLiveResult {
            val tok = parsed.hdnea.ifEmpty {
                extractHdnea(parsed.hlsBitrates.auto) ?: extractHdnea(parsed.mpdResult)
                    ?: extractHdnea(parsed.resultUrl) ?: ""
            }
            if (tok.isEmpty()) return parsed
            val add = { u: String -> appendHdnea(u, tok) }
            return parsed.copy(
                hlsBitrates = parsed.hlsBitrates.map(add),
                resultUrl = add(parsed.resultUrl),
                mpdResult = add(parsed.mpdResult),
                mpdBitrates = parsed.mpdBitrates.map(add),
                licenseUrl = add(parsed.licenseUrl),
                hdnea = tok,
            )
        }
    }
}

/** The (URL-decoded) `__hdnea__` or `hdnea` token in [url], if any. */
fun extractHdnea(url: String): String? {
    if (url.isEmpty()) return null
    for (key in listOf("__hdnea__=", "hdnea=")) {
        val idx = url.indexOf(key)
        if (idx < 0) continue
        val rest = url.substring(idx + key.length)
        val tok = rest.substringBefore('&')
        if (tok.isNotEmpty()) return percentDecode(tok) ?: tok
    }
    return null
}

/** [url] without its `hdnea` / `__hdnea__` query parameters (unchanged when it isn't an http URL). */
fun stripHdnea(url: String): String {
    val parsed = url.toHttpUrlOrNull() ?: return url
    return parsed.newBuilder()
        .removeAllQueryParameters("hdnea")
        .removeAllQueryParameters("__hdnea__")
        .build()
        .toString()
}

/** Adds `hdnea=<token>` to [url] unless it already carries one. */
fun appendHdnea(url: String, token: String): String {
    if (url.isEmpty() || token.isEmpty() || url.contains("hdnea=")) return url
    val sep = if (url.contains('?')) '&' else '?'
    return "$url${sep}hdnea=$token"
}

/** The `__hdnea__` token set by a CDN reply's `Set-Cookie` headers, if any. */
fun extractHdneaFromSetCookie(setCookies: List<String>): String? {
    for (s in setCookies) {
        for (part in s.split(';')) {
            val p = part.trim()
            if (p.startsWith("__hdnea__=") && p.length > "__hdnea__=".length) return p.removePrefix("__hdnea__=")
        }
    }
    return null
}

/** Percent-decoding without `+` → space; null when the result isn't valid UTF-8. */
private fun percentDecode(s: String): String? {
    val out = ByteArrayOutputStream(s.length)
    var i = 0
    while (i < s.length) {
        val c = s[i]
        if (c == '%' && i + 2 < s.length) {
            val hi = Character.digit(s[i + 1], 16)
            val lo = Character.digit(s[i + 2], 16)
            if (hi >= 0 && lo >= 0) {
                out.write(hi * 16 + lo)
                i += 3
                continue
            }
        }
        out.write(c.toString().toByteArray(Charsets.UTF_8))
        i++
    }
    return try {
        Charsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(out.toByteArray()))
            .toString()
    } catch (_: CharacterCodingException) {
        null
    }
}

/** Loose JSON readers with the exact rules of jiotv.rs (`value_to_id`, `value_to_bool`…). */
internal object JioJson {
    fun parse(s: String): JsonElement = AppJson.parseToJsonElement(s)

    private fun prim(v: JsonElement?): JsonPrimitive? = v as? JsonPrimitive

    /** A JSON string's value (not numbers or booleans), like serde's `as_str`. */
    fun str(v: JsonElement?): String? = prim(v)?.takeIf { it.isString }?.content

    private fun numberLong(p: JsonPrimitive): Long? = if (p.isString || p.booleanOrNull != null) null else p.longOrNull

    /** Numbers as written, strings trimmed; anything else empty. */
    fun id(v: JsonElement?): String {
        val p = prim(v) ?: return ""
        if (p.isString) return p.content.trim()
        if (p.booleanOrNull != null || p.content == "null") return ""
        return p.content
    }

    fun int(v: JsonElement?): Int? {
        val p = prim(v) ?: return null
        if (p.isString) return p.content.trim().toIntOrNull()
        p.booleanOrNull?.let { return if (it) 1 else 0 }
        return numberLong(p)?.toInt()
    }

    fun long(v: JsonElement?): Long? {
        val p = prim(v) ?: return null
        if (p.isString) return p.content.trim().toLongOrNull()
        return numberLong(p)
    }

    fun bool(v: JsonElement?): Boolean {
        val p = prim(v) ?: return false
        if (p.isString) {
            val t = p.content.trim()
            return t.equals("true", true) || t == "1" || t.equals("yes", true)
        }
        p.booleanOrNull?.let { return it }
        return (numberLong(p) ?: 0L) != 0L
    }
}
