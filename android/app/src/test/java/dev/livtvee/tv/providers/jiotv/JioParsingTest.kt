package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.JioCredentials
import dev.livtvee.tv.core.Quality
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Ports of the `#[cfg(test)]` tests in src/jiotv.rs, plus checks of the proxy's Jio helpers. */
class JioParsingTest {
    @Test
    fun hdneaExtractAndStrip() {
        val url = "https://cdn.jio.com/bpk-tv/stream.m3u8?__hdnea__=st=1~exp=2~acl=/*&foo=bar"
        assertEquals("st=1~exp=2~acl=/*", extractHdnea(url))
        assertEquals("https://cdn.jio.com/bpk-tv/stream.m3u8?foo=bar", stripHdnea(url))
        assertEquals("https://cdn.jio.com/a.m3u8", stripHdnea("https://cdn.jio.com/a.m3u8?hdnea=x"))
        assertEquals("not a url?hdnea=1", stripHdnea("not a url?hdnea=1"))
        assertEquals("a b", extractHdnea("https://x/y?hdnea=a%20b"))
        assertEquals("a+b", extractHdnea("https://x/y?hdnea=a+b"))
        assertNull(extractHdnea("https://x/y?foo=1"))
        assertNull(extractHdnea(""))
    }

    @Test
    fun appendHdneaOnlyWhenMissing() {
        assertEquals("https://x/a.mpd?hdnea=t", appendHdnea("https://x/a.mpd", "t"))
        assertEquals("https://x/a.mpd?q=1&hdnea=t", appendHdnea("https://x/a.mpd?q=1", "t"))
        assertEquals("https://x/a.mpd?hdnea=old", appendHdnea("https://x/a.mpd?hdnea=old", "t"))
        assertEquals("", appendHdnea("", "t"))
        assertEquals("https://x/s.ts?__hdnea__=t", JioPlayback.appendHdneaParam("https://x/s.ts", "t"))
    }

    @Test
    fun hdneaFromSetCookie() {
        val headers = listOf("other=1; Path=/", "__hdnea__=st=9~exp=10~hmac=ab; Domain=.jio.com; Path=/")
        assertEquals("st=9~exp=10~hmac=ab", extractHdneaFromSetCookie(headers))
        assertNull(extractHdneaFromSetCookie(listOf("__hdnea__=; Path=/")))
        assertNull(extractHdneaFromSetCookie(emptyList()))
    }

    @Test
    fun preferDashWhenFallbackHlsAndMpdPresent() {
        val res = JioLiveResult(
            hlsBitrates = Bitrates(auto = "https://cdn.jio.com/Fallback/stream.m3u8"),
            mpdResult = "https://cdn.jio.com/bpk-tv/stream.mpd",
            licenseUrl = "https://tv.media.jio.com/drm/license",
            isDrm = true,
        )
        assertTrue(res.shouldPreferDash())
    }

    @Test
    fun preferDashWheneverIsDrmAndMpdPresent() {
        val res = JioLiveResult(
            hlsBitrates = Bitrates(auto = "https://cdn.jio.com/bpk-tv/Channel/index.m3u8"),
            mpdResult = "https://cdn.jio.com/bpk-tv/Channel/index.mpd",
            isDrm = true,
            algoName = "timesplay",
        )
        assertTrue(res.shouldPreferDash())
    }

    @Test
    fun preferHlsForPlainBpkTvStreams() {
        val plain = JioLiveResult(
            hlsBitrates = Bitrates(auto = "https://cdn.jio.com/bpk-tv/Ch/index.m3u8?x=1"),
            mpdResult = "https://cdn.jio.com/bpk-tv/Ch/index.mpd",
            licenseUrl = "https://lic",
        )
        assertFalse(plain.shouldPreferDash())
        assertFalse(plain.wantsDash(Quality.Auto))
        assertFalse(JioLiveResult(hlsBitrates = Bitrates(auto = "https://a/b.m3u8"), isDrm = true).shouldPreferDash())
        assertTrue(JioLiveResult(mpdResult = "https://a/b.mpd").wantsDash(Quality.High))
    }

    @Test
    fun bitrateSelectionFallsBackInOrder() {
        val all = Bitrates("a", "h", "m", "l")
        assertEquals("a", all.select(Quality.Auto))
        assertEquals("m", all.select(Quality.Medium))
        assertEquals("l", all.select(Quality.Low))
        assertEquals("h", Bitrates(auto = "a", high = "h").select(Quality.Low))
        assertEquals("a", Bitrates(auto = "a", medium = "m").select(Quality.High))
        assertEquals("m", Bitrates(medium = "m", low = "l").select(Quality.Auto))
        assertEquals("", Bitrates().select(Quality.Auto))
        val r = JioLiveResult(resultUrl = "https://x/live.M3U8?t=1", mpdResult = "https://x/live.mpd")
        assertEquals("https://x/live.M3U8?t=1", r.selectBestHls(Quality.High))
        assertEquals("https://x/live.mpd", r.selectBestMpd(Quality.High))
        assertEquals("https://x/r.mpd", JioLiveResult(resultUrl = "https://x/r.mpd").selectBestMpd(Quality.Auto))
    }

    @Test
    fun liveUrlOutputParsesAndGetsHdnea() {
        val json = """{
          "code": 200,
          "result": "https://jiotvmblive.cdn.jio.com/bpk-tv/Ch_MOB/Fallback/index.m3u8?__hdnea__=st=1~exp=2~hmac=ff",
          "bitrates": {"auto": "https://jiotvmblive.cdn.jio.com/bpk-tv/Ch_MOB/Fallback/index.m3u8?__hdnea__=st=1~exp=2~hmac=ff",
                       "high": "https://jiotvmblive.cdn.jio.com/bpk-tv/Ch_MOB/Fallback/high.m3u8", "medium": 5},
          "mpd": {"result": "https://jiotvmbcod.cdn.jio.com/bpk-tv/Ch_MOB/WDVLive/index.mpd",
                  "key": " https://tv.media.jio.com/streams_live/license ",
                  "high": "https://jiotvmbcod.cdn.jio.com/bpk-tv/Ch_MOB/WDVLive/high.mpd"},
          "isDRM": true,
          "algoName": "timesplay"
        }"""
        val parsed = JioApi.parseLiveUrlOutput(JioJson.parse(json))
        assertEquals("", parsed.hlsBitrates.medium)
        assertEquals("https://tv.media.jio.com/streams_live/license", parsed.licenseUrl)
        assertEquals("https://jiotvmbcod.cdn.jio.com/bpk-tv/Ch_MOB/WDVLive/high.mpd", parsed.mpdBitrates.high)
        assertTrue(parsed.isDrm)
        assertEquals("timesplay", parsed.algoName)
        assertEquals("", parsed.hdnea)

        val res = JioApi.withHdnea(parsed)
        assertEquals("st=1~exp=2~hmac=ff", res.hdnea)
        assertEquals("https://tv.media.jio.com/streams_live/license?hdnea=st=1~exp=2~hmac=ff", res.licenseUrl)
        assertEquals("https://jiotvmbcod.cdn.jio.com/bpk-tv/Ch_MOB/WDVLive/index.mpd?hdnea=st=1~exp=2~hmac=ff", res.mpdResult)
        // Like Rust, only an existing `hdnea=` (not `__hdnea__=`) stops the append.
        assertEquals(parsed.hlsBitrates.auto + "&hdnea=st=1~exp=2~hmac=ff", res.hlsBitrates.auto)
        assertTrue(res.shouldPreferDash())

        // keyUrl wins over mpd.key; isDRM must be a real boolean.
        val other = JioApi.parseLiveUrlOutput(JioJson.parse("""{"keyUrl":"https://k","mpd":{"key":"https://m"},"isDRM":"true"}"""))
        assertEquals("https://k", other.licenseUrl)
        assertFalse(other.isDrm)
        assertEquals(JioLiveResult(), JioApi.parseLiveUrlOutput(JioJson.parse("[]")))
    }

    @Test
    fun channelHelpersHandleJioMixedJsonTypes() {
        val sample = JioJson.parse(
            """{"channel_id": 143, "channel_order": "0", "isHidden": 0, "isHD": true, "isCatchupAvailable": 1}""",
        ) as kotlinx.serialization.json.JsonObject
        assertEquals("143", JioJson.id(sample["channel_id"]))
        assertEquals(0, JioJson.int(sample["channel_order"]))
        assertFalse(JioJson.bool(sample["isHidden"]))
        assertTrue(JioJson.bool(sample["isHD"]))
        assertTrue(JioJson.bool(sample["isCatchupAvailable"]))
        assertEquals("", JioJson.id(null))
        assertEquals("", JioJson.id(JioJson.parse("true")))
        assertEquals(1, JioJson.int(JioJson.parse("true")))
        assertTrue(JioJson.bool(JioJson.parse("\" Yes \"")))
        assertFalse(JioJson.bool(JioJson.parse("\"y\"")))
    }

    @Test
    fun channelListMergesAndMapsLikeDesktop() {
        val auth = JioApi.parseChannelList(
            """{"result":[
              {"channel_id":143,"channel_name":"Zed HD","logoUrl":"Zed.png","channelCategoryId":5,"channelLanguageId":"1",
               "isHD":true,"channel_order":"2","business_type":" Premium ","channel_desc":" Desc "},
              {"channel_id":"9","channel_name":"Hidden","isHidden":"true"},
              {"channel_id":0,"channel_name":"Zero"}
            ]}""",
        )!!
        val def = JioApi.parseChannelList(
            """{"result":[
              {"channel_id":"143","channel_name":"Dup"},
              {"channel_id":"5","channel_name":"alpha","logoUrl":"https://l/a.png","description":"D2","isCatchupAvailable":"1"},
              {"channel_id":6,"channel_name":"Beta","channel_order":1}
            ]}""",
        )!!
        val seen = HashSet<String>()
        val merged = (auth + def).filter { seen.add(JioJson.id(it["channel_id"])) }
        val chans = JioApi.buildChannels(merged)
        assertEquals(listOf("jio:6", "jio:143", "jio:5"), chans.map { it.id })
        val zed = chans[1]
        assertEquals("143", zed.rawId)
        assertEquals("Zed HD", zed.name)
        assertEquals("https://jiotv.catchup.cdn.jio.com/dare_images/images/Zed.png", zed.logoUrl)
        assertEquals("Entertainment", zed.group)
        assertEquals("Hindi", zed.regionOrLang)
        assertTrue(zed.isHd && zed.isDrm && zed.requiresSubscription)
        assertEquals("Desc", zed.description)
        val alpha = chans[2]
        assertEquals("https://l/a.png", alpha.logoUrl)
        assertEquals("Other", alpha.group)
        assertEquals("D2", alpha.description)
        assertTrue(alpha.isCatchupAvailable)
        assertFalse(alpha.isDrm)
        assertNull(JioApi.parseChannelList("<html>"))
        assertEquals(970, JioConst.DRM_CHANNEL_IDS.size)
    }

    @Test
    fun epgParserHandlesMixedEpochAndDesc() {
        val sample = JioJson.parse(
            """{"epg": [{
                "srno": "261218144000",
                "showname": "Test Show",
                "showtime": "23:00:00",
                "description": "",
                "episode_desc": "Episode summary",
                "startEpoch": 1797614580000,
                "endEpoch": "1797618599000",
                "isCatchupAvailable": true
            }, {"showname": "Bad", "startEpoch": 5, "endEpoch": 4},
               {"showname": " ", "startEpoch": 1797610000, "endEpoch": 1797614000, "stbCatchupAvailable": "yes"}]}""",
        )
        val list = JioApi.parseEpgJson(sample, "144")
        assertEquals(2, list.size)
        val p = list[1]
        assertEquals(261218144000L, p.srno)
        assertEquals("Test Show", p.title)
        assertEquals("Episode summary", p.description)
        assertEquals(1797614580000L, p.startMs)
        assertEquals(1797618599000L, p.endMs)
        assertEquals("jio:144", p.channelId)
        assertTrue(p.isCatchupAvailable)
        assertEquals("Show", list[0].title)
        assertEquals(1797610000000L, list[0].startMs)
        assertTrue(list[0].isCatchupAvailable)
        assertTrue(JioApi.parseEpgJson(null, "1").isEmpty())
    }

    @Test
    fun playbackError3012IsUserFriendly() {
        val msg = formatPlaybackApiError(403, """{"code":3012,"message":"No eligible plans found"}""")
        assertTrue(msg.contains("Subscription required"))
        assertFalse(msg.contains("3012"))
        assertEquals("JioTV playback unavailable (400): Bad channel", formatPlaybackApiError(400, """{"message":"Bad channel"}"""))
        assertEquals("This channel isn't available on JioTV right now.", formatPlaybackApiError(404, ""))
    }

    @Test
    fun htmlErrorPagesAreNeverShown() {
        val body = "<?xml version=\"1.0\"?><!DOCTYPE html><html><head><title>503 backend read error</title></head></html>"
        val msg = formatPlaybackApiError(503, body)
        assertFalse(msg, msg.contains('<'))
        assertTrue(msg.contains("503"))
        val teapot = formatPlaybackApiError(418, body)
        assertFalse(teapot, teapot.contains('<'))
    }

    @Test
    fun shortErrorBodyTrimsAndHidesHtml() {
        assertEquals("", shortErrorBody("  "))
        assertEquals("", shortErrorBody("<html>x</html>"))
        assertEquals(": oops", shortErrorBody(" oops "))
        assertEquals(2 + 140, shortErrorBody("x".repeat(500)).length)
    }

    @Test
    fun sessionRejectionOnlyCountsClientErrors() {
        assertTrue(isSessionRejection(401, ""))
        assertTrue(isSessionRejection(419, "{}"))
        assertTrue(isSessionRejection(400, """{"message":"Invalid refresh token"}"""))
        assertFalse(isSessionRejection(400, """{"message":"bad request"}"""))
        assertFalse(isSessionRejection(500, "token expired"))
        assertFalse(isSessionRejection(503, ""))
        assertFalse(isSessionRejection(429, "too many requests"))
    }

    @Test
    fun phoneAndJwtHelpers() {
        assertEquals("KzkxOTg3NjU0MzIxMA==", JioAuth.formatPhoneB64(" 9876543210 "))
        assertEquals("Kzk3NzEyMzQ1Njc4", JioAuth.formatPhoneB64("+97712345678"))
        // {"exp":1700000000} in URL-safe base64 without padding.
        assertEquals(1_700_000_000L, JioAuth.jwtExp("e30.eyJleHAiOjE3MDAwMDAwMDB9.sig"))
        assertNull(JioAuth.jwtExp("opaque-token"))
        assertNull(JioAuth.jwtExp("a.eyJleHAiOiIxIn0.b"))
    }

    @Test
    fun requestHeadersMatchTheProxy() {
        val creds = JioCredentials(
            ssoToken = "sso", uniqueId = "u", crm = "crm", accessToken = "at", deviceId = "dev",
        )
        val auth = JioPlayback.authHeaders(creds, "143", "")
        assertEquals("1", auth["lbcookie"])
        assertEquals("crm", auth["userid"])
        assertEquals("143", auth["channel_id"])
        assertEquals("143", auth["channelid"])
        assertNull(auth["srno"])
        assertNull(auth["uid"])
        assertTrue(auth.keys.all { it == it.lowercase() })

        val cdn = JioPlayback.cdnHeaders(creds, "143", "tok")
        assertEquals(JioConst.USER_AGENT_PLAYTV, cdn["user-agent"])
        assertEquals("__hdnea__=tok", cdn["cookie"])
        assertEquals("at", cdn["accesstoken"])
        assertEquals(setOf("user-agent", "cookie"), JioPlayback.cdnHeaders(creds, "143", "tok", includeAuth = false).keys)
        assertEquals(JioConst.KEY_SRNO, JioPlayback.keyHeaders(creds, "143", null)["srno"])

        val api = JioPlayback.playbackApiHeaders(creds, "143", "20261222", "sid-1")
        assertEquals("android_mobile", api["x-platform"])
        assertEquals("sid-1", api["sid"])
        assertEquals("20261222", api["srno"])

        // geturl and beginsession name the subscriber (a JioFiber plan's owner), never the uid.
        val fiber = creds.copy(uid = "uid-1", crm = "sub-1")
        assertEquals("uid-1", JioPlayback.authHeaders(fiber)["userid"])
        val sub = JioPlayback.subscriberHeaders(fiber)
        assertEquals("sub-1", sub["userid"])
        assertNull(sub["usertype"])
        assertEquals("sub-1", JioPlayback.playbackApiHeaders(fiber, "143", "", "s", subscriber = true)["userid"])
        assertEquals("uid-1", JioPlayback.playbackApiHeaders(fiber, "143", "", "s")["userid"])

        // The CDN's own cookies go back with the token, which replaces a stored one.
        assertEquals("a=1; __hdnea__=tok", JioPlayback.cookieHeader(mapOf("a" to "1", "__hdnea__" to "old"), "tok"))
        assertEquals("__hdnea__=old", JioPlayback.cookieHeader(mapOf("__hdnea__" to "old"), null))
        assertNull(JioPlayback.cookieHeader(emptyMap(), null))
        assertEquals("a=1; __hdnea__=tok", JioPlayback.cdnHeaders(creds, "143", "tok", cookies = mapOf("a" to "1"))["cookie"])

        // 2026-12-22T09:08:07Z
        val now = 1_797_930_487_000L
        assertEquals("261222090807000", JioPlayback.licenceSrno(now))
        val cookie = JioPlayback.licenceCookie(listOf("a=1; Path=/", "bad", "__hdnea__=fresh; Path=/"), "old")
        assertEquals("a=1; __hdnea__=fresh", cookie)
        assertEquals("__hdnea__=old", JioPlayback.licenceCookie(emptyList(), "old"))
        assertNull(JioPlayback.licenceCookie(emptyList(), null))
        val lic = JioPlayback.licenceHeaders(creds, "143", cookie, now)
        assertEquals("261222090807000", lic["srno"])
        assertEquals("application/octet-stream", lic["content-type"])
        assertEquals(JioConst.USER_AGENT_PLAYTV, lic["user-agent"])
        assertEquals(cookie, lic["cookie"])
    }
}
