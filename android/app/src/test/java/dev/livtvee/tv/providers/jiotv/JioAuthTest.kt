package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.JioCredentials
import kotlinx.coroutines.runBlocking
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import okio.ByteString.Companion.encodeUtf8
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Sign-in and token logic against a fake JioTV (no network: an interceptor answers every call). */
class JioAuthTest {
    private class FakeStore(var saved: JioCredentials = JioCredentials()) : JioTokenStore {
        var cleared = false
        override fun load() = saved
        override fun save(c: JioCredentials) {
            saved = c
            cleared = false
        }
        override fun clear() {
            saved = JioCredentials()
            cleared = true
        }
    }

    private class Fake {
        val seen = ArrayList<Pair<Request, String>>()
        val routes = LinkedHashMap<String, Pair<Int, String>>()

        val client: OkHttpClient = OkHttpClient.Builder().addInterceptor(
            Interceptor { chain ->
                val req = chain.request()
                val body = req.body?.let { b -> Buffer().also { b.writeTo(it) }.readUtf8() }.orEmpty()
                seen += req to body
                val url = req.url.toString()
                val (code, text) = routes.entries.firstOrNull { url.startsWith(it.key) }?.value ?: (404 to "")
                Response.Builder().request(req).protocol(Protocol.HTTP_1_1).code(code).message("")
                    .body(text.toResponseBody("application/json".toMediaType())).build()
            },
        ).build()
    }

    private val signedIn = JioCredentials(
        ssoToken = "sso", uniqueId = "uniq", crm = "crm", uid = "uid", accessToken = "at", refreshToken = "rt",
        lbCookie = "7", deviceId = "dev123", lastTokenRefreshTs = 0, lastSsoRefreshTs = 0,
    )

    @Test
    fun verifyOtpSavesTokensAndBeginsSession(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.VERIFY_OTP_V2_URL] = 200 to """{"authToken":"AT","refreshToken":"RT","ssoToken":"SSO",
            "lbCookie":"3","sessionAttributes":{"user":{"subscriberId":"S1","unique":"U1","uid":"ID1"}}}"""
        fake.routes[JioConst.BEGIN_SESSION_URL] = 200 to "{}"
        val store = FakeStore()
        val auth = JioAuth(store, "abcdef0123456789", fake.client) { 1_000_000L }
        val out = auth.verifyOtp("9876543210", " 123456 ").getOrThrow()
        val creds = (out as VerifyOtpOutcome.Success).credentials
        assertEquals("S1", creds.crm)
        assertEquals("abcdef0123456789", creds.deviceId)
        assertEquals(1_000L, creds.lastTokenRefreshTs)
        assertEquals(creds, store.saved)
        assertEquals(2, creds.signInV)
        assertTrue(auth.isLoggedIn)
        val (req, body) = fake.seen.first()
        assertTrue(body.contains("\"otp\":\"123456\""))
        assertTrue(body.contains("KzkxOTg3NjU0MzIxMA=="))
        assertEquals(JioConst.APP_KEY, req.header("appkey"))
        assertEquals(JioConst.BEGIN_SESSION_URL, fake.seen[1].first.url.toString())
        assertEquals("SSO", fake.seen[1].first.header("ssotoken"))
    }

    @Test
    fun verifyOtpReportsDeviceLimitThenExpiresOthers(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.VERIFY_OTP_V2_URL] = 200 to """{"data":{"tempToken":"TMP",
            "sessionAttributes":{"user":{"subscriberId":"S1","unique":"U1","uid":"ID1"}}}}"""
        fake.routes[JioConst.EXPIRE_ALL_USERS_URL] = 200 to """{"data":{"ssoToken":"SSO","authToken":"AT","refreshToken":"RT"}}"""
        val store = FakeStore()
        val auth = JioAuth(store, "dev", fake.client) { 5_000L }
        assertEquals(VerifyOtpOutcome.DeviceLimit, auth.verifyOtp("+911234567890", "1").getOrThrow())
        assertFalse(auth.isLoggedIn)
        val creds = auth.expireOtherDevicesAndFinish().getOrThrow()
        assertEquals("U1", creds.uniqueId)
        assertEquals("1", creds.lbCookie)
        assertEquals("TMP", fake.seen[1].first.header("temptoken"))
        assertTrue(auth.isLoggedIn)
        assertTrue(auth.expireOtherDevicesAndFinish().isFailure)
    }

    @Test
    fun failedOtpGivesShortMessage(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.SEND_OTP_URL] = 503 to "<html><body>down</body></html>"
        val auth = JioAuth(FakeStore(), "dev", fake.client)
        assertEquals(
            "JioTV's sign-in isn't responding right now (error 503). Try again in a minute.",
            auth.sendOtp("9876543210").exceptionOrNull()?.message,
        )
    }

    @Test
    fun signInErrorsArePlainSentences() {
        assertEquals(
            "JioTV only signs in Jio mobile numbers, not JioFiber landlines or other networks.",
            signInError(true, 400, """{"code":1002,"message":"Please login with a Jio phone number"}"""),
        )
        assertEquals(
            "That code is wrong or has expired. Check the SMS, or send a new code.",
            signInError(false, 400, """{"code":1003,"message":"Invalid OTP"}"""),
        )
        assertEquals("Number blocked.", signInError(true, 403, """{"message":"number blocked"}"""))
        assertEquals("Too many tries. Wait a few minutes, then try again.", signInError(true, 429, ""))
        assertEquals("Couldn't send the code (error 400). Try again.", signInError(true, 400, "<html>x</html>"))
    }

    @Test
    fun typedNumbersLoseTheirPrefix() {
        assertEquals("2212345678", JioAuth.phoneDigits("022 1234 5678"))
        assertEquals("9876543210", JioAuth.phoneDigits("+91 98765 43210"))
        assertEquals("9123456789", JioAuth.phoneDigits("9123456789"))
        assertEquals("9198765", JioAuth.phoneDigits("9198765"))
        assertEquals("9876543210", JioAuth.phoneDigits("98765432101"))
    }

    @Test
    fun accountTypeComesFromTheToken() {
        fun token(json: String) = "h." + json.encodeUtf8().base64Url().trimEnd('=') + ".s"
        assertEquals("JIO", JioAuth.accountType(token("""{"userType":"JIO"}""")))
        assertEquals("JIO", JioAuth.accountType(token("""{"data":{"userType":"JIO"}}""")))
        assertNull(JioAuth.accountType(token("""{"exp":1}""")))
        assertNull(JioAuth.accountType("at"))
    }

    @Test
    fun paywallPlaceholderMeansNotInThePlan(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.PLAYBACK_OFFICIAL_URL] =
            200 to """{"result":"https://c/bpk-tv/Sony_PayWall/Fallback/index.m3u8?a=1"}"""
        val auth = JioAuth(FakeStore(fresh), "dev", fake.client) { 10_000_000L }
        val err = JioSdk(auth, JioApi(auth), "11", "x").liveUrl("144", official = true).exceptionOrNull()
        assertEquals(SUBSCRIPTION_REQUIRED_MSG, err?.message)
    }

    @Test
    fun rejectedRefreshSignsOutAndFlagsIt(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_URL] = 400 to """{"message":"Invalid refresh token"}"""
        val store = FakeStore(signedIn)
        val auth = JioAuth(store, "other", fake.client) { 10_000_000L }
        assertEquals(SessionCheck.Revoked, auth.checkSession())
        assertTrue(store.cleared)
        assertEquals(JioCredentials(deviceId = "dev123"), auth.credentials.value)
        assertTrue(auth.takeSessionRevoked())
        assertFalse(auth.takeSessionRevoked())
    }

    @Test
    fun serverErrorKeepsTheSession(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_URL] = 502 to "token expired"
        val auth = JioAuth(FakeStore(signedIn), "dev", fake.client) { 10_000_000L }
        assertTrue(auth.checkSession() is SessionCheck.Unreachable)
        assertTrue(auth.isLoggedIn)
        assertFalse(auth.takeSessionRevoked())
    }

    @Test
    fun ensureFreshTokensRefreshesOnlyWhatIsDue(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_URL] = 200 to """{"authToken":"AT2"}"""
        fake.routes[JioConst.REFRESH_SSO_TOKEN_URL] = 200 to """{"ssoToken":"SSO2"}"""
        val nowSec = 100_000L
        // Access refreshed 6000 s ago (due); SSO refreshed an hour ago (not due).
        val creds = signedIn.copy(lastTokenRefreshTs = nowSec - 6000, lastSsoRefreshTs = nowSec - 3600)
        val store = FakeStore(creds)
        val auth = JioAuth(store, "dev", fake.client) { nowSec * 1000 }
        auth.ensureFreshTokens()
        assertEquals(listOf(JioConst.REFRESH_ACCESS_TOKEN_URL), fake.seen.map { it.first.url.toString() })
        assertEquals("AT2", store.saved.accessToken)
        assertEquals("rt", store.saved.refreshToken)
        assertEquals(nowSec, store.saved.lastTokenRefreshTs)

        // Now the SSO token is due too (20 h).
        fake.seen.clear()
        val auth2 = JioAuth(FakeStore(creds.copy(lastTokenRefreshTs = nowSec, lastSsoRefreshTs = nowSec - 20 * 3600)), "dev", fake.client) {
            nowSec * 1000
        }
        auth2.ensureFreshTokens()
        assertEquals(listOf(JioConst.REFRESH_SSO_TOKEN_URL), fake.seen.map { it.first.url.toString() })
        assertEquals("SSO2", auth2.credentials.value.ssoToken)
        assertEquals("uniq", fake.seen[0].first.header("uniqueid"))
    }

    @Test
    fun playbackApiFailuresAreFriendly(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.PLAYBACK_URL] = 403 to """{"code":3012,"message":"No eligible plans found"}"""
        val auth = JioAuth(FakeStore(signedIn.copy(lastTokenRefreshTs = 10_000, lastSsoRefreshTs = 10_000)), "dev", fake.client) {
            10_000_000L
        }
        val api = JioApi(auth)
        val err = api.getLiveUrl("143").exceptionOrNull()?.message.orEmpty()
        assertTrue(err, err.startsWith("Subscription required"))
        val req = fake.seen.single().first
        assertEquals("143", req.header("channel_id"))
        assertEquals("android_mobile", req.header("x-platform"))
        assertEquals("19700101", req.header("srno"))
        assertTrue(fake.seen.single().second.contains("stream_type=Seek"))

        assertEquals(
            "Please sign in to JioTV first.",
            JioApi(JioAuth(FakeStore(), "dev", fake.client)).getLiveUrl("143").exceptionOrNull()?.message,
        )
    }

    @Test
    fun playbackApiReturnsTokenisedUrls(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.PLAYBACK_URL] = 200 to """{"result":"https://c/bpk-tv/x/index.m3u8?__hdnea__=tok",
            "bitrates":{"high":"https://c/bpk-tv/x/high.m3u8"}}"""
        val auth = JioAuth(FakeStore(signedIn.copy(lastTokenRefreshTs = 10_000, lastSsoRefreshTs = 10_000)), "dev", fake.client) {
            10_000_000L
        }
        val live = JioApi(auth).getLiveUrl("5").getOrThrow()
        assertEquals("tok", live.hdnea)
        assertEquals("https://c/bpk-tv/x/high.m3u8?hdnea=tok", live.hlsBitrates.high)
        assertFalse(live.shouldPreferDash())
    }

    @Test
    fun logoutForgetsTokensButKeepsDevice(): Unit = runBlocking {
        val fake = Fake()
        val store = FakeStore(signedIn)
        val auth = JioAuth(store, "dev", fake.client)
        assertTrue(auth.logout().isSuccess)
        assertTrue(store.cleared)
        assertEquals("dev123", auth.credentials.value.deviceId)
        assertFalse(auth.isLoggedIn)
        assertTrue(fake.seen.single().second.contains("\"refreshToken\":\"rt\""))
        assertNull(fake.seen.single().first.header("ssotoken"))
    }

    @Test
    fun verifyFallsBackToV1OnlyWhenV2IsMissing(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.VERIFY_OTP_V1_URL] = 200 to """{"authToken":"AT","refreshToken":"RT","ssoToken":"SSO",
            "sessionAttributes":{"user":{"subscriberId":"S1","unique":"U1","uid":"ID1"}}}"""
        val auth = JioAuth(FakeStore(), "dev", fake.client) { 1_000_000L }
        assertTrue(auth.verifyOtp("9876543210", "123456").getOrThrow() is VerifyOtpOutcome.Success)
        assertEquals(
            listOf(JioConst.VERIFY_OTP_V2_URL, JioConst.VERIFY_OTP_V1_URL),
            fake.seen.take(2).map { it.first.url.toString() },
        )

        val wrong = Fake()
        wrong.routes[JioConst.VERIFY_OTP_V2_URL] = 400 to """{"message":"Invalid OTP"}"""
        assertTrue(JioAuth(FakeStore(), "dev", wrong.client).verifyOtp("9876543210", "1").isFailure)
        assertEquals(1, wrong.seen.size)
    }

    @Test
    fun refusedRefreshTriesTheAppsV2Refresh(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_URL] = 400 to """{"message":"Invalid refresh token"}"""
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_V2_URL] = 200 to """{"authToken":"AT2","refreshToken":"RT2"}"""
        val store = FakeStore(signedIn)
        val auth = JioAuth(store, "dev", fake.client) { 10_000_000L }
        assertEquals(SessionCheck.Active, auth.checkSession())
        assertEquals("AT2", store.saved.accessToken)
        assertEquals("RT2", store.saved.refreshToken)
        val v2 = fake.seen[1].first
        assertEquals(JioConst.REFRESH_ACCESS_TOKEN_V2_URL, v2.url.toString())
        assertEquals("at", v2.header("accesstoken"))
        assertEquals("uniq", v2.header("uniqueId"))
    }

    @Test
    fun v2SignInRenewsThroughV2AndNeverEarly(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.REFRESH_ACCESS_TOKEN_V2_URL] = 200 to """{"authToken":"AT2"}"""
        val store = FakeStore(signedIn.copy(signInV = 2))
        val auth = JioAuth(store, "dev", fake.client) { 10_000_000L }
        auth.ensureFreshTokens()
        assertEquals(0, fake.seen.size)
        assertTrue(auth.refreshAccessToken().isSuccess)
        assertEquals(JioConst.REFRESH_ACCESS_TOKEN_V2_URL, fake.seen.single().first.url.toString())
        assertEquals("AT2", store.saved.accessToken)
        assertEquals("rt", store.saved.refreshToken)
        assertEquals(2, store.saved.signInV)

        // A v2 refusal ends the session without asking v1.
        val refused = Fake()
        refused.routes[JioConst.REFRESH_ACCESS_TOKEN_V2_URL] = 401 to "{}"
        val auth2 = JioAuth(FakeStore(signedIn.copy(signInV = 2)), "dev", refused.client) { 10_000_000L }
        assertEquals(SessionCheck.Revoked, auth2.checkSession())
        assertEquals(1, refused.seen.size)
    }

    @Test
    fun officialWayAsksAsTheJioTvAppDoes(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[epg0] = 200 to """{"epg":[{"srno":251225183000123,"showname":"News","showtime":"18:30:00",
            "startEpoch":9000,"endEpoch":11000}]}"""
        fake.routes[JioConst.PLAYBACK_OFFICIAL_URL] = 200 to """{"result":"https://c/bpk-tv/x/index.m3u8",
            "mpd":{"result":"https://c/bpk-tv/x/index.mpd","key":"https://k/lic"}}"""
        val auth = JioAuth(FakeStore(fresh), "dev", fake.client) { 10_000_000L }
        val sdk = JioSdk(auth, JioApi(auth), "11", "Acme Box")
        val play = sdk.liveUrl("144", official = true).getOrThrow()
        // The Widevine stream, although there is a live HLS one.
        assertEquals(SdkPlay("https://c/bpk-tv/x/index.mpd", true, "https://k/lic", 251225183000123, true), play)
        val (req, form) = fake.seen.last()
        assertEquals(JioConst.PLAYBACK_OFFICIAL_URL, req.url.toString())
        assertEquals(
            "stream_type=Seek&channel_id=144&programId=251225183000123&srno=20251225183&begin=19700101T023000&end=19700101T030320",
            form,
        )
        assertEquals("at", req.header("accesstoken"))
        assertNull(req.header("ssotoken"))
        assertNull(req.header("x-platform"))
        assertEquals("315", req.header("versionCode"))
        assertEquals("crm", req.header("userId"))
        assertEquals("315", sdk.streamHeaders("144", play)["versioncode"])
    }

    private val fresh = signedIn.copy(lastTokenRefreshTs = 10_000, lastSsoRefreshTs = 10_000)
    private val epg0 = "https://jiotvapi.cdn.jio.com/apis/v1.3/getepg/get?offset=0&channel_id=144"

    @Test
    fun sdkAsksForTheProgrammeOnNowWithTheSdkHeaders(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.BEGIN_SESSION_URL] = 200 to "{}"
        fake.routes[epg0] = 200 to """{"epg":[{"srno":251225183000123,"showname":"News","showtime":"18:30:00",
            "startEpoch":9000,"endEpoch":11000}]}"""
        fake.routes[JioConst.PLAYBACK_URL] = 200 to """{"result":"https://c/bpk-tv/x/index.m3u8?__hdnea__=t",
            "mpd":{"result":"https://c/bpk-tv/x/index.mpd","key":"https://k/lic"}}"""
        val auth = JioAuth(FakeStore(fresh), "dev", fake.client) { 10_000_000L }
        val sdk = JioSdk(auth, JioApi(auth), "11", "Acme Box")
        val play = sdk.liveUrl("144").getOrThrow()
        assertEquals(SdkPlay("https://c/bpk-tv/x/index.m3u8?__hdnea__=t", false, "https://k/lic", 251225183000123), play)

        val begin = fake.seen.first().first
        assertEquals(JioConst.BEGIN_SESSION_URL, begin.url.toString())
        assertEquals("crm", begin.header("userId"))
        assertEquals("false", begin.header("isott"))
        val (req, form) = fake.seen.last()
        assertEquals(JioConst.PLAYBACK_URL, req.url.toString())
        assertEquals(
            "stream_type=Seek&channel_id=144&programId=251225183000123&showtime=183000&srno=20251225183&begin=&end=",
            form,
        )
        assertEquals("crm", req.header("userId"))
        assertEquals("crm", req.header("crmid"))
        assertEquals("android_mobile", req.header("x-platform"))
        assertEquals("144", req.header("channel_id"))
        assertEquals("Acme Box", req.header("dm"))
        assertEquals("11", req.header("osVersion"))
        assertEquals("", req.header("camid"))
        assertNull(req.header("usertype"))
        assertNull(req.header("srno"))

        // The session is begun once.
        sdk.liveUrl("144").getOrThrow()
        assertEquals(1, fake.seen.count { it.first.url.toString() == JioConst.BEGIN_SESSION_URL })

        val h = sdk.streamHeaders("144", play)
        assertEquals("uid", h["userId"])
        assertEquals("251225183000123", h["srno"])
        assertEquals("144", h["channelid"])
        assertEquals("android", h["x-platform"])
        assertEquals("plaYtv/7.1.8 (Linux;Android 11) ExoPlayerLib/1.3.1", sdk.userAgent)
    }

    @Test
    fun sdkRefusalIsFriendly(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.PLAYBACK_URL] = 403 to """{"code":3012,"message":"No eligible plans found"}"""
        suspend fun error(c: JioCredentials): String {
            val auth = JioAuth(FakeStore(c), "dev", fake.client) { 10_000_000L }
            return JioSdk(auth, JioApi(auth), "11", "x").liveUrl("144").exceptionOrNull()?.message.orEmpty()
        }
        val err = error(fresh.copy(signInV = 2))
        assertTrue(err, err.startsWith("Subscription required") && err.endsWith("(JioTV error 3012)"))
        // Tokens from the older sign-in: say what to do about it.
        assertTrue(error(fresh).contains("sign in again"))
        // No guide: the blank form, programId 0.
        assertTrue(fake.seen.last().second.contains("programId=0&showtime=000000&srno=20&"))
    }

    @Test
    fun sdkPicksDashWhenTheHlsPathIsDead() {
        fun parse(s: String) = JioSdk.parsePlay(JioJson.parse(s) as kotlinx.serialization.json.JsonObject, 7)
        val dead = parse("""{"result":"https://c/Fallback/x.m3u8","mpd":{"result":"https://c/x.mpd?a=1","key":"https://k"}}""")
        assertEquals(SdkPlay("https://c/x.mpd?a=1", true, "https://k", 7), dead.getOrThrow())
        val old = parse("""{"result":"https://c/old/Sony_SAB.m3u8","mpd":{"result":"https://c/s.mpd","key":"https://k"}}""")
        assertTrue(old.getOrThrow().dash)
        assertTrue(parse("""{"mpd":{"result":"https://c/s.mpd"}}""").isFailure)
        assertTrue(parse("""{"code":1}""").isFailure)
    }
}
