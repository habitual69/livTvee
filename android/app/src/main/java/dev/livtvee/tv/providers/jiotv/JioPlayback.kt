package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.JioCredentials
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.ConcurrentHashMap

/**
 * Pure request-building helpers for JioTV playback, ported from `build_auth_headers` in
 * `src/jiotv.rs` and the Jio parts of `src/proxy.rs` (`fetch_jio_cdn`, the AES key fetch and
 * `drm_license_handler`). No network and no Media3 here.
 *
 * Every map uses lower-case header names, so later entries replace earlier ones the way the Rust
 * `HeaderMap` does. Pass them to a data source as default request properties.
 */
object JioPlayback {
    /** JioTV's API headers for [creds]. Empty values are left out, as in Rust. */
    fun authHeaders(creds: JioCredentials, channelId: String = "", srno: String = ""): Map<String, String> {
        val lb = creds.lbCookie.ifEmpty { "1" }
        val uid = creds.uid.ifEmpty { creds.crm }
        val pairs = listOf(
            "user-agent" to JioConst.USER_AGENT_OKHTTP,
            "accept" to "application/json",
            "devicetype" to "phone",
            "os" to "android",
            "osversion" to "13",
            "versioncode" to JioConst.VERSION_CODE,
            "appkey" to JioConst.APP_KEY,
            "appname" to JioConst.APP_NAME,
            "lbcookie" to lb,
            "usertype" to "JIO",
            "usergroup" to JioConst.USER_GROUP,
            "languageid" to "6",
            "isott" to "false",
            "x-platform" to "android",
            "accesstoken" to creds.accessToken,
            "ssotoken" to creds.ssoToken,
            "crmid" to creds.crm,
            "subscriberid" to creds.crm,
            "userid" to uid,
            "uniqueid" to creds.uniqueId,
            "deviceid" to creds.deviceId,
        )
        val h = LinkedHashMap<String, String>()
        for ((k, v) in pairs) if (v.isNotEmpty() && isHeaderSafe(v)) h[k] = v
        if (channelId.isNotEmpty() && isHeaderSafe(channelId)) {
            h["channel_id"] = channelId
            h["channelid"] = channelId
        }
        if (srno.isNotEmpty() && isHeaderSafe(srno)) h["srno"] = srno
        return h
    }

    /**
     * Headers for a `geturl` call that names the subscriber, as the JioTV player SDK sends them: `userid` is the subscriber id, not the account's uid, and there is no
     * `usertype`. A JioFiber plan belongs to the subscriber id, so with the uid JioTV answers
     * "no eligible plans" for the plan's channels.
     */
    fun subscriberHeaders(creds: JioCredentials, channelId: String = "", srno: String = ""): Map<String, String> {
        val h = LinkedHashMap(authHeaders(creds, channelId, srno))
        h.remove("usertype")
        if (creds.crm.isNotEmpty() && isHeaderSafe(creds.crm)) h["userid"] = creds.crm
        return h
    }

    /**
     * Headers for the playback (`geturl`) API call: auth headers ([subscriberHeaders] when
     * [subscriber]) plus `x-platform` and a session id.
     */
    fun playbackApiHeaders(
        creds: JioCredentials,
        channelId: String,
        srno: String,
        sid: String,
        subscriber: Boolean = false,
    ): Map<String, String> {
        val base = if (subscriber) subscriberHeaders(creds, channelId, srno) else authHeaders(creds, channelId, srno)
        return base + mapOf("x-platform" to "android_mobile", "sid" to sid)
    }

    /**
     * Headers for CDN requests (manifests and segments), like the proxy's `fetch_jio_cdn`: the
     * auth headers for [channelId] (HLS) or none (DASH/DRM, [includeAuth] false), the player
     * User-Agent and the `__hdnea__` cookie. Range is left to the player.
     */
    fun cdnHeaders(
        creds: JioCredentials,
        channelId: String,
        hdnea: String?,
        includeAuth: Boolean = true,
        cookies: Map<String, String> = emptyMap(),
    ): Map<String, String> {
        val h = LinkedHashMap<String, String>()
        if (includeAuth) h += authHeaders(creds, channelId)
        h["user-agent"] = JioConst.USER_AGENT_PLAYTV
        cookieHeader(cookies, hdnea)?.let { h["cookie"] = it }
        return h
    }

    /**
     * The CDN's own cookies ([cookies], name to value, from earlier `Set-Cookie` replies) plus
     * `__hdnea__` from [hdnea], which wins over a stored one. Null when there is nothing to send.
     */
    fun cookieHeader(cookies: Map<String, String>, hdnea: String?): String? {
        val pairs = ArrayList<String>()
        for ((k, v) in cookies) if (k != "__hdnea__" && isHeaderSafe(k) && isHeaderSafe(v)) pairs += "$k=$v"
        val tok = hdnea?.takeIf { it.isNotEmpty() && isHeaderSafe(it) } ?: cookies["__hdnea__"]?.takeIf { isHeaderSafe(it) }
        if (!tok.isNullOrEmpty()) pairs += hdneaCookie(tok)
        return pairs.takeIf { it.isNotEmpty() }?.joinToString("; ")
    }

    /** Headers for an HLS AES-128 key request (the proxy's `JioKey` upstream). */
    fun keyHeaders(creds: JioCredentials, channelId: String, hdnea: String?): Map<String, String> {
        val h = LinkedHashMap(authHeaders(creds, channelId, JioConst.KEY_SRNO))
        h["user-agent"] = JioConst.USER_AGENT_PLAYTV
        if (!hdnea.isNullOrEmpty() && isHeaderSafe(hdnea)) h["cookie"] = hdneaCookie(hdnea)
        return h
    }

    /** `__hdnea__=<token>`, the CDN cookie. */
    fun hdneaCookie(token: String): String = "__hdnea__=$token"

    /** The licence `srno`: UTC time as `yyMMddHHmmss` followed by `000`. */
    fun licenceSrno(nowMs: Long = System.currentTimeMillis()): String = utc("yyMMddHHmmss", nowMs) + "000"

    /**
     * The licence request's Cookie header: every `name=value` pair from the `Set-Cookie` headers of
     * a HEAD request on the MPD (pass an empty list to skip that step), plus `__hdnea__` when no
     * pair carries it. Null when there is nothing to send.
     */
    fun licenceCookie(mpdSetCookies: List<String>, hdnea: String?): String? {
        val pairs = ArrayList<String>()
        for (sc in mpdSetCookies) {
            val pair = sc.split(';').first().trim()
            if (pair.contains('=')) pairs += pair
        }
        if (!hdnea.isNullOrEmpty() && pairs.none { it.startsWith("__hdnea__=") }) pairs += hdneaCookie(hdnea)
        return pairs.takeIf { it.isNotEmpty() }?.joinToString("; ")
    }

    /**
     * Headers for the Widevine licence POST (the body is the raw CDM challenge, sent as is to the
     * licence URL from [JioLiveResult.licenseUrl]): auth headers with `srno` from [licenceSrno],
     * the player User-Agent, `application/octet-stream` and [cookie].
     */
    fun licenceHeaders(
        creds: JioCredentials,
        channelId: String,
        cookie: String?,
        nowMs: Long = System.currentTimeMillis(),
    ): Map<String, String> {
        val h = LinkedHashMap(authHeaders(creds, channelId, licenceSrno(nowMs)))
        h["user-agent"] = JioConst.USER_AGENT_PLAYTV
        h["content-type"] = "application/octet-stream"
        if (!cookie.isNullOrEmpty() && isHeaderSafe(cookie)) h["cookie"] = cookie
        return h
    }

    /**
     * Adds `__hdnea__=<token>` to a media URL unless it already has an hdnea parameter: what the
     * proxy does to every URI in a rewritten JioTV playlist.
     */
    fun appendHdneaParam(url: String, token: String?): String {
        if (url.isEmpty() || token.isNullOrEmpty() || url.contains("hdnea=")) return url
        val sep = if (url.contains('?')) '&' else '?'
        return "$url${sep}__hdnea__=$token"
    }

    internal fun utc(pattern: String, ms: Long): String =
        SimpleDateFormat(pattern, Locale.US).apply { timeZone = TimeZone.getTimeZone("UTC") }.format(Date(ms))

    /** OkHttp rejects header values outside printable ASCII; Rust skipped them the same way. */
    internal fun isHeaderSafe(v: String): Boolean = v.all { it == '\t' || it in ' '..'~' }
}

/**
 * The latest `__hdnea__` CDN token per raw channel id (the proxy's `hdnea_cache`). Fill it from
 * [JioLiveResult.hdnea] and from `Set-Cookie` headers on CDN replies ([extractHdneaFromSetCookie]).
 */
class HdneaCache {
    private val map = ConcurrentHashMap<String, String>()

    fun get(channelId: String): String? = map[channelId]

    fun clear() = map.clear()

    fun set(channelId: String, token: String) {
        if (token.isNotEmpty()) map[channelId] = token
    }

    fun remove(channelId: String) {
        map.remove(channelId)
    }

    /** Cached token, else the one in [url]. */
    fun effective(channelId: String, url: String): String? = get(channelId) ?: extractHdnea(url)
}
