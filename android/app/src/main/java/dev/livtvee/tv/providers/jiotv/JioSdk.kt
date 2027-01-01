package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.DebugLog
import dev.livtvee.tv.core.EpgProgram
import dev.livtvee.tv.core.JioCredentials
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.FormBody
import java.util.UUID

/**
 * A stream from [JioSdk]: the URL, whether it is DASH, its Widevine licence URL, the programme's
 * srno, and whether the official app's request ([JioSdk.liveUrl]) gave it.
 */
data class SdkPlay(
    val url: String,
    val dash: Boolean,
    val license: String,
    val srno: Long,
    val official: Boolean = false,
)

/**
 * The JioTV player SDK's way of starting a channel, request for request. This is what plays
 * JioFiber and other plans that the mobile request ([JioApi.getLiveUrl]) turns down:
 *
 * - `beginsession` once, naming the subscriber;
 * - `geturl` with the SDK's headers (`userId` is the subscriber id) and a `Seek` form naming
 *   the programme on now (Jio answers "no eligible plans" for entitled channels without it);
 * - the HLS `result` unless that path is dead, else the DASH `mpd`;
 * - the player sends [streamHeaders] on every request, keeps the CDN's cookies and asks the
 *   licence URL directly (see `PlayerHost.playJioSdk`).
 */
class JioSdk(
    private val auth: JioAuth,
    private val api: JioApi,
    private val osVersion: String,
    private val deviceModel: String,
) {
    private val http get() = auth.http

    private var sessionBegun = false
    private val sessionLock = Mutex()

    /** User-Agent for the player's requests. */
    val userAgent: String get() = playerUserAgent(osVersion)

    /** Headers for every manifest, segment and licence request of [play]. */
    fun streamHeaders(rawChannelId: String, play: SdkPlay): Map<String, String> =
        streamHeaders(auth.credentials.value, rawChannelId, play.srno.toString(), osVersion) +
            if (play.official) mapOf("versioncode" to JioConst.OFFICIAL_VERSION_CODE) else emptyMap()

    /**
     * The live stream of [rawChannelId], for the programme on now: asked for as the player SDK does, or
     * with [official] as the JioTV app itself does (read from its version 7.1.0): `v1/geturl`
     * with the access token only, the programme's begin and end times, and the Widevine stream
     * whenever there is one.
     */
    suspend fun liveUrl(rawChannelId: String, official: Boolean = false): Result<SdkPlay> {
        auth.ensureFreshTokens()
        if (!auth.isLoggedIn) return Result.failure(JioException("Please sign in to JioTV first."))
        beginSessionOnce()
        val now = auth.nowMs()
        val onNow = api.fetchEpg(rawChannelId, 0).firstOrNull { now in it.startMs..it.endMs }
        val resp = geturl(rawChannelId, onNow, official).getOrElse { return Result.failure(it) }
        val creds = auth.credentials.value
        DebugLog.add(
            "geturl ${if (official) "v1 app" else "v1.1 sdk"} ch=$rawChannelId programme=${if (onNow == null) "none" else if (onNow.srno == null) "no id" else "yes"} " +
                "sign-in=v${creds.signInV} uid=${if (creds.uid.isEmpty()) "missing" else "ok"} -> ${resp.code}${jioCode(resp)}",
        )
        if (!auth.isLoggedIn) return Result.failure(JioException(SESSION_ENDED_MSG))
        if (!resp.ok) return Result.failure(JioException(refusal(resp, auth.credentials.value.signInV)))
        val json = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
            ?: return Result.failure(JioException("JioTV sent an unreadable playback reply."))
        val mpd = json["mpd"] as? JsonObject
        DebugLog.add("  hls=${JioJson.str(json["result"])} mpd=${JioJson.str(mpd?.get("result"))} key=${JioJson.str(mpd?.get("key"))}")
        if (isPaywall(json)) return Result.failure(JioException(SUBSCRIPTION_REQUIRED_MSG))
        val srno = onNow?.srno ?: 0
        return if (official) parseOfficial(json, srno) else parsePlay(json, srno)
    }

    /** POSTs the live form; on 419 renews the access token and asks once more. */
    private suspend fun geturl(rawChannelId: String, program: EpgProgram?, official: Boolean): Result<JioResponse> {
        val form = if (official) officialForm(rawChannelId, program) else liveForm(rawChannelId, program)
        val url = if (official) JioConst.PLAYBACK_OFFICIAL_URL else JioConst.PLAYBACK_URL
        suspend fun send(c: JioCredentials): Result<JioResponse> {
            val body = FormBody.Builder().apply { form.forEach { (k, v) -> add(k, v) } }.build()
            val sdk = geturlHeaders(c, rawChannelId, osVersion, deviceModel, UUID.randomUUID().toString())
            val headers = if (official) officialHeaders(sdk) else sdk
            return http.jioCall(request(url, headers).post(body).build(), "Couldn't reach JioTV")
        }
        val used = auth.credentials.value
        val first = send(used)
        return if (first.getOrNull()?.code == 419 && renewed(used)) send(auth.credentials.value) else first
    }

    /** True once a newer access token than [used]'s is in place (a parallel call may have fetched it). */
    private suspend fun renewed(used: JioCredentials): Boolean =
        auth.credentials.value.let { it.isLoggedIn && it.accessToken != used.accessToken } ||
            auth.refreshAccessToken().isSuccess

    private suspend fun beginSessionOnce() = sessionLock.withLock {
        if (!sessionBegun) beginSession()
        sessionBegun = true
    }

    /** The SDK's `beginsession`: the app's headers naming the subscriber. Best effort. */
    private suspend fun beginSession() {
        suspend fun go(c: JioCredentials) = http.jioCall(
            request(JioConst.BEGIN_SESSION_URL, beginSessionHeaders(c, osVersion)).get().build(),
            "",
        ).getOrNull()?.code
        val used = auth.credentials.value
        var code = go(used)
        if (code == 419 && renewed(used)) code = go(auth.credentials.value)
        DebugLog.add("beginsession -> $code")
    }

    internal companion object {
        /**
         * What to show for a refused `geturl`, with JioTV's own error number. A "not in your plan"
         * for tokens from the older sign-in may be the sign-in's fault, so that says what to do.
         */
        fun refusal(resp: JioResponse, signInV: Int): String {
            val msg = formatPlaybackApiError(resp.code, resp.body)
            if (msg != SUBSCRIPTION_REQUIRED_MSG) return msg
            val json = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
            val code = (json?.get("code") as? JsonPrimitive)?.longOrNull ?: resp.code
            val text = if (signInV >= 2) {
                msg
            } else {
                "JioTV says this channel isn't in your plan. Sign out of JioTV and sign in again, then try it once more."
            }
            return "$text (JioTV error $code)"
        }

        /**
         * True when JioTV answered with its placeholder (".../Sony_PayWall/...", which is a 404):
         * how `v1/geturl` says the plan doesn't include the channel.
         */
        fun isPaywall(j: JsonObject): Boolean =
            listOf(j["result"], (j["mpd"] as? JsonObject)?.get("result")).any { JioJson.str(it).orEmpty().contains("paywall", ignoreCase = true) }

        fun playerUserAgent(osVersion: String) = "plaYtv/7.1.8 (Linux;Android $osVersion) ExoPlayerLib/1.3.1"

        /** OkHttp refuses values outside printable ASCII; empty values are sent, as the SDK does. */
        private fun safe(pairs: List<Pair<String, String>>): Map<String, String> =
            LinkedHashMap<String, String>().apply { for ((k, v) in pairs) if (JioPlayback.isHeaderSafe(v)) put(k, v) }

        /** The player SDK's `geturl` headers. */
        fun geturlHeaders(c: JioCredentials, channelId: String, osVersion: String, dm: String, sid: String) = safe(
            listOf(
                "user-agent" to JioConst.USER_AGENT_OKHTTP,
                "appkey" to JioConst.APP_KEY,
                "devicetype" to "phone",
                "os" to "android",
                "deviceId" to c.deviceId,
                "versionCode" to JioConst.VERSION_CODE,
                "osVersion" to osVersion,
                "isott" to "false",
                "dm" to dm,
                "x-platform" to "android_mobile",
                "uniqueId" to c.uniqueId,
                "usergroup" to JioConst.USER_GROUP,
                "languageId" to "6",
                "userId" to c.crm,
                "sid" to sid,
                "crmid" to c.crm,
                "channel_id" to channelId,
                "langid" to "",
                "camid" to "",
                "accesstoken" to c.accessToken,
                "ssotoken" to c.ssoToken,
                "subscriberId" to c.crm,
                "lbcookie" to c.lbCookie.ifEmpty { "1" },
            ),
        )

        /** The JioTV app's own `geturl` headers: the SDK's without the SSO token and platform. */
        fun officialHeaders(sdk: Map<String, String>): Map<String, String> =
            sdk - setOf("ssotoken", "x-platform") + ("versionCode" to JioConst.OFFICIAL_VERSION_CODE)

        /** The JioTV app's own live form: no showtime, and the programme's times in GMT. */
        fun officialForm(rawChannelId: String, program: EpgProgram?): List<Pair<String, String>> {
            fun gmt(ms: Long?) = ms?.let { JioPlayback.utc("yyyyMMdd'T'HHmmss", it) }.orEmpty()
            return liveForm(rawChannelId, program).filter { it.first != "showtime" }.map { (k, v) ->
                k to when (k) {
                    "begin" -> gmt(program?.startMs)
                    "end" -> gmt(program?.endMs)
                    else -> v
                }
            }
        }

        /** The JioTV app's stream choice: the Widevine `mpd` whenever there is one, else the HLS `result`. */
        fun parseOfficial(j: JsonObject, srno: Long): Result<SdkPlay> {
            val mpd = j["mpd"] as? JsonObject
            val url = JioJson.str(mpd?.get("result")).orEmpty()
            val key = JioJson.str(mpd?.get("key")).orEmpty().trim()
            if (url.isEmpty() || key.isEmpty()) return parsePlay(j, srno).map { it.copy(official = true) }
            return Result.success(SdkPlay(url, true, key, srno, official = true))
        }

        /** The app's headers on playback calls and on every stream request. */
        fun streamHeaders(c: JioCredentials, channelId: String, srno: String, osVersion: String) = safe(
            listOf(
                "uniqueId" to c.uniqueId,
                "ssotoken" to c.ssoToken,
                "accesstoken" to c.accessToken,
                "subscriberId" to c.crm,
                "deviceId" to c.deviceId,
                "userId" to c.uid,
                "os" to "android",
                "devicetype" to "phone",
                "appkey" to JioConst.APP_KEY,
                "appName" to JioConst.APP_NAME,
                "versioncode" to JioConst.VERSION_CODE,
                "osVersion" to osVersion,
                "x-platform" to "android",
                "usergroup" to JioConst.USER_GROUP,
                "lbcookie" to c.lbCookie.ifEmpty { "1" },
                "channelid" to channelId,
                "srno" to srno,
                "crmid" to c.crm,
            ),
        )

        fun beginSessionHeaders(c: JioCredentials, osVersion: String): Map<String, String> =
            streamHeaders(c, "0", "0", osVersion) + safe(
                listOf("user-agent" to JioConst.USER_AGENT_OKHTTP, "userId" to c.crm, "isott" to "false"),
            )

        /** The live `Seek` form for [program] (the one on now; null: none known, programId 0). */
        fun liveForm(rawChannelId: String, program: EpgProgram?): List<Pair<String, String>> {
            val srno = program?.srno ?: 0L
            val showtime = (program?.showtime?.takeIf { it.isNotEmpty() } ?: "000000").replace(":", "")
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

        /**
         * The play reply: the HLS `result`, unless its path is dead (`/Fallback/` or not on
         * the `/bpk-tv/` CDN), then the DASH `mpd` result with its licence `key`.
         */
        fun parsePlay(j: JsonObject, srno: Long): Result<SdkPlay> {
            val mpd = j["mpd"] as? JsonObject
            val hls = JioJson.str(j["result"]).orEmpty()
            val mpdUrl = JioJson.str(mpd?.get("result")).orEmpty()
            val hlsPath = hls.substringBefore('?')
            val hlsLooksDead = hls.isNotEmpty() && !hlsPath.endsWith(".mpd") &&
                (hlsPath.contains("/Fallback/") || !hlsPath.contains("/bpk-tv/"))
            val url = if (hlsLooksDead) mpdUrl.ifEmpty { hls } else hls.ifEmpty { mpdUrl }
            if (url.isEmpty()) return Result.failure(JioException("JioTV didn't send a stream for this channel."))
            val dash = url.substringBefore('?').endsWith(".mpd")
            val license = JioJson.str(mpd?.get("key")).orEmpty()
            if (dash && license.isEmpty()) return Result.failure(JioException("JioTV sent a protected stream without its licence."))
            return Result.success(SdkPlay(url, dash, license, srno))
        }
    }
}
