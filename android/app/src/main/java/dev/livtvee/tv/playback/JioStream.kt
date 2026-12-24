package dev.livtvee.tv.playback

import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.exoplayer.drm.ExoMediaDrm
import androidx.media3.exoplayer.drm.HttpMediaDrmCallback
import androidx.media3.exoplayer.drm.MediaDrmCallback
import androidx.media3.exoplayer.drm.MediaDrmCallbackException
import androidx.media3.datasource.DataSpec
import androidx.core.net.toUri
import dev.livtvee.tv.core.JioCredentials
import dev.livtvee.tv.providers.jiotv.HdneaCache
import dev.livtvee.tv.providers.jiotv.JioApi
import dev.livtvee.tv.providers.jiotv.JioPlayback
import dev.livtvee.tv.providers.jiotv.extractHdneaFromSetCookie
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.Response
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * What the desktop proxy does for a JioTV stream, as an OkHttp interceptor on the player's
 * requests: every manifest, segment and key request gets the channel's headers and `__hdnea__`
 * token, relative segment URLs get the playlist's query back (Media3 drops it when resolving
 * them), and a fresh token from a CDN `Set-Cookie` is used from then on.
 *
 * With [subscriberMode] (a stream from [dev.livtvee.tv.providers.jiotv.JioApi.subscriberMode],
 * such as a JioFiber plan's), every other cookie the CDN sets is sent back too and DASH requests
 * carry the same headers as HLS, as the JioTV player SDK does. Otherwise the requests are the
 * ones that work for mobile plans.
 */
class JioInterceptor(
    private val creds: () -> JioCredentials,
    private val rawChannelId: String,
    manifestUrl: String,
    private val dash: Boolean,
    private val tokens: HdneaCache,
    private val subscriberMode: Boolean = false,
) : Interceptor {
    /** The CDN's cookies for this stream, name to value. */
    private val cookies = ConcurrentHashMap<String, String>()

    /** The manifest's query without the token, added to URLs that have no query of their own. */
    private val baseQuery: String = manifestUrl.toHttpUrlOrNull()?.encodedQuery.orEmpty()
        .split('&')
        .filter { it.isNotEmpty() && !it.startsWith("hdnea=") && !it.startsWith("__hdnea__=") }
        .joinToString("&")

    override fun intercept(chain: Interceptor.Chain): Response {
        val req = chain.request()
        var url = req.url.toString()
        val token = tokens.effective(rawChannelId, url)
        if (baseQuery.isNotEmpty() && req.url.encodedQuery == null) url += "?$baseQuery"
        url = JioPlayback.appendHdneaParam(url, token)

        val path = req.url.encodedPath.lowercase()
        val isKey = "key" in path && MEDIA_EXT.none { path.endsWith(it) }
        val headers = when {
            isKey -> JioPlayback.keyHeaders(creds(), rawChannelId, token)
            subscriberMode -> JioPlayback.cdnHeaders(creds(), rawChannelId, token, cookies = cookies)
            else -> JioPlayback.cdnHeaders(creds(), rawChannelId, token, includeAuth = !dash)
        }
        val b = req.newBuilder().url(url)
        headers.forEach { (k, v) -> b.header(k, v) }
        val res = chain.proceed(b.build())
        val setCookies = res.headers("set-cookie")
        extractHdneaFromSetCookie(setCookies)?.let { tokens.set(rawChannelId, it) }
        if (subscriberMode) for (sc in setCookies) {
            val pair = sc.substringBefore(';').trim()
            val name = pair.substringBefore('=', "").trim()
            if (name.isNotEmpty() && name != "__hdnea__") cookies[name] = pair.substringAfter('=')
        }
        return res
    }

    private companion object {
        val MEDIA_EXT = listOf(".ts", ".m3u8", ".aac", ".mp4", ".m4s", ".mpd", ".vtt")
    }
}

/**
 * Widevine licences for JioTV go through [JioApi.requestLicence] (cookies from the MPD, a fresh
 * `srno`, one retry after a token refresh), like the desktop's licence relay.
 */
@OptIn(UnstableApi::class)
class JioDrmCallback(
    private val api: JioApi,
    private val licenceUrl: String,
    private val mpdUrl: String,
    private val rawChannelId: String,
    private val hdnea: () -> String?,
    dataSource: DataSource.Factory,
) : MediaDrmCallback {
    private val provisioning = HttpMediaDrmCallback(null, dataSource)

    override fun executeProvisionRequest(uuid: UUID, request: ExoMediaDrm.ProvisionRequest): MediaDrmCallback.Response =
        provisioning.executeProvisionRequest(uuid, request)

    override fun executeKeyRequest(uuid: UUID, request: ExoMediaDrm.KeyRequest): MediaDrmCallback.Response =
        runBlocking { api.requestLicence(licenceUrl, mpdUrl, rawChannelId, request.data, hdnea()) }
            .map { MediaDrmCallback.Response(it) }
            .getOrElse { e ->
                throw MediaDrmCallbackException(
                    DataSpec(licenceUrl.toUri()),
                    licenceUrl.toUri(),
                    emptyMap(),
                    0,
                    e,
                )
            }
}
