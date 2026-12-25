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

        /** Answers before [routes] when it returns a reply (it sees the request and its body). */
        var respond: ((Request, String) -> Pair<Int, String>?)? = null

        val client: OkHttpClient = OkHttpClient.Builder().addInterceptor(
            Interceptor { chain ->
                val req = chain.request()
                val body = req.body?.let { b -> Buffer().also { b.writeTo(it) }.readUtf8() }.orEmpty()
                seen += req to body
                val url = req.url.toString()
                val (code, text) = respond?.invoke(req, body)
                    ?: routes.entries.firstOrNull { url.startsWith(it.key) }?.value ?: (404 to "")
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
        fake.routes[JioConst.VERIFY_OTP_V1_URL] = 200 to """{"authToken":"AT","refreshToken":"RT","ssoToken":"SSO",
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
        fake.routes[JioConst.VERIFY_OTP_V1_URL] = 200 to """{"data":{"tempToken":"TMP",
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
        assertEquals("Send OTP failed (503)", auth.sendOtp("9876543210").exceptionOrNull()?.message)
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
        // The mobile request first, unchanged; then the subscriber request, refused as well.
        val calls = fake.seen.filter { it.first.url.toString().startsWith(JioConst.PLAYBACK_URL) }
        assertEquals(2, calls.size)
        val req = calls[0].first
        assertEquals("143", req.header("channel_id"))
        assertEquals("android_mobile", req.header("x-platform"))
        assertEquals("19700101", req.header("srno"))
        assertEquals("uid", req.header("userid"))
        assertEquals("JIO", req.header("usertype"))
        assertTrue(calls[0].second.contains("stream_type=Seek"))
        assertEquals("crm", calls[1].first.header("userid"))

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
    fun planChannelsFallBackToTheSubscriberRequest(): Unit = runBlocking {
        val fake = Fake()
        val ok = 200 to """{"result":"https://c/bpk-tv/x/index.m3u8?__hdnea__=tok"}"""
        val refused = 403 to """{"code":3012,"message":"No eligible plans found"}"""
        // Like a JioFiber plan: JioTV serves the channel only to the subscriber id, and only when
        // the request names the programme on now.
        fake.respond = { req, body ->
            if (!req.url.toString().startsWith(JioConst.PLAYBACK_URL)) {
                null
            } else if (req.header("userid") == "crm" && body.contains("programId=251225183000123")) {
                ok
            } else {
                refused
            }
        }
        // The guide's programme on now (the clock is 10,000 s; epochs are in seconds).
        fake.routes["https://jiotvapi.cdn.jio.com/apis/v1.3/getepg/get"] = 200 to """{"epg":[
            {"srno":251225183000123,"showname":"Now","showtime":"18:30:00","startEpoch":9000,"endEpoch":11000}]}"""
        val auth = JioAuth(FakeStore(signedIn.copy(lastTokenRefreshTs = 10_000, lastSsoRefreshTs = 10_000)), "dev", fake.client) {
            10_000_000L
        }
        val api = JioApi(auth)
        fun playbackCalls() = fake.seen.filter { it.first.url.toString().startsWith(JioConst.PLAYBACK_URL) }
        assertFalse(api.subscriberMode)
        assertEquals("tok", api.getLiveUrl("144").getOrThrow().hdnea)
        assertTrue(api.subscriberMode)
        assertEquals(2, playbackCalls().size)
        val plan = playbackCalls()[1]
        assertNull(plan.first.header("usertype"))
        assertNull(plan.first.header("srno"))
        assertEquals(
            "stream_type=Seek&channel_id=144&programId=251225183000123&showtime=183000&srno=20251225183&begin=&end=",
            plan.second,
        )

        // The next channel goes straight to the subscriber request.
        fake.seen.clear()
        assertTrue(api.getLiveUrl("145").isSuccess)
        assertEquals(listOf("crm"), playbackCalls().map { it.first.header("userid") })
    }

    @Test
    fun planFormWithoutAProgrammeIsTheBlankOne() {
        val api = JioApi(JioAuth(FakeStore(), "dev", Fake().client))
        assertEquals(
            listOf(
                "stream_type" to "Seek", "channel_id" to "7", "programId" to "0", "showtime" to "000000",
                "srno" to "20", "begin" to "", "end" to "",
            ),
            api.planLiveForm("7", null),
        )
    }

    @Test
    fun mobilePlansSendOneUnchangedRequest(): Unit = runBlocking {
        val fake = Fake()
        fake.routes[JioConst.PLAYBACK_URL] = 200 to """{"result":"https://c/bpk-tv/x/index.m3u8?__hdnea__=tok"}"""
        val auth = JioAuth(FakeStore(signedIn.copy(lastTokenRefreshTs = 10_000, lastSsoRefreshTs = 10_000)), "dev", fake.client) {
            10_000_000L
        }
        val api = JioApi(auth)
        assertTrue(api.getLiveUrl("143").isSuccess)
        assertFalse(api.subscriberMode)
        val req = fake.seen.single().first
        assertEquals("uid", req.header("userid"))
        assertEquals("JIO", req.header("usertype"))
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
}
