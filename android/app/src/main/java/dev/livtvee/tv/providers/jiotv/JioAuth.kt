package dev.livtvee.tv.providers.jiotv

import dev.livtvee.tv.core.Http
import dev.livtvee.tv.core.DebugLog
import dev.livtvee.tv.core.JioCredentials
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okio.ByteString.Companion.decodeBase64
import okio.ByteString.Companion.encodeUtf8
import java.io.IOException
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/** Where JioTV tokens are kept (the app's `core.CredentialStore` fits this). */
interface JioTokenStore {
    fun load(): JioCredentials
    fun save(c: JioCredentials)
    fun clear()
}

/** A JioTV failure; [message] is a short sentence fit to show the user. */
class JioException(message: String, cause: Throwable? = null) : Exception(message, cause)

/** What verifying an OTP led to. */
sealed interface VerifyOtpOutcome {
    data class Success(val credentials: JioCredentials) : VerifyOtpOutcome

    /** The account is signed in on too many devices: offer [JioAuth.expireOtherDevicesAndFinish]. */
    data object DeviceLimit : VerifyOtpOutcome
}

/** Result of asking JioTV whether this device's session is still valid. */
sealed interface SessionCheck {
    data object Active : SessionCheck
    data object SignedOut : SessionCheck

    /** JioTV rejected the session; local tokens have been cleared. */
    data object Revoked : SessionCheck

    /** Couldn't tell (offline, timeout, JioTV error). The session is kept. */
    data class Unreachable(val reason: String) : SessionCheck
}

internal data class PendingDeviceLimit(
    val tempToken: String,
    val lbCookie: String,
    val uniqueId: String,
    val subscriberId: String,
    val uid: String,
)

/** The playback error for JioTV's "no eligible plans" reply. */
const val SUBSCRIPTION_REQUIRED_MSG = "Subscription required: This channel needs a JioTV premium plan, and the number you signed in with doesn't have one."

const val SESSION_ENDED_MSG =
    "You were signed out of JioTV because your account was used on another device. Sign in again to keep watching."

/**
 * True when a failed token call means the session is gone, rather than a network or server
 * problem. Only client errors count, so being offline or a JioTV outage never signs anyone out.
 */
fun isSessionRejection(status: Int, body: String): Boolean = when (status) {
    401, 403, 419, 440 -> true
    400, 404, 410, 422 -> {
        val b = body.lowercase()
        listOf("token", "expired", "invalid", "session", "logged", "unauthori", "device").any { b.contains(it) }
    }
    else -> false
}

/** The address is gone or its server is failing, so the older one is worth a try. */
internal fun isMissingOrDown(status: Int) = status == 404 || status == 405 || status == 410 || status >= 500

/** ": <text>" for a short plain-text response body; nothing for HTML/XML pages or empty bodies. */
internal fun shortErrorBody(body: String): String {
    val text = body.trim()
    if (text.isEmpty() || text.startsWith('<') || text.contains("<html") || text.contains("<!DOCTYPE")) return ""
    val short = text.codePoints().limit(140).toArray().let { String(it, 0, it.size) }
    return ": $short"
}

/**
 * A plain sentence for a failed sign-in call ([sending]: sending the code, else checking it),
 * never the raw reply: JioTV answers with JSON like `{"code":1002,"message":"Please login with a
 * Jio phone number"}`, or an HTML page when it is down.
 */
internal fun signInError(sending: Boolean, status: Int, body: String): String {
    val v = runCatching { JioJson.parse(body) }.getOrNull() as? JsonObject
    val code = (v?.get("code") as? JsonPrimitive)?.content?.trim()
    val msg = JioJson.str(v?.get("message"))?.trim().orEmpty()
    val low = msg.lowercase()
    return when {
        code == "1002" || "jio phone" in low || "jio number" in low ->
            "JioTV only signs in Jio mobile numbers, not JioFiber landlines or other networks."
        status == 429 -> "Too many tries. Wait a few minutes, then try again."
        status in 500..599 -> "JioTV's sign-in isn't responding right now (error $status). Try again in a minute."
        !sending && ("otp" in low || "invalid" in low || "incorrect" in low || "expired" in low) ->
            "That code is wrong or has expired. Check the SMS, or send a new code."
        msg.isNotEmpty() && !msg.startsWith('<') ->
            msg.take(140).replaceFirstChar { it.uppercase() }.let { if (it.endsWith('.')) it else "$it." }
        !sending && status in 400..401 -> "That code is wrong or has expired. Check the SMS, or send a new code."
        sending -> "Couldn't send the code (error $status). Try again."
        else -> "Couldn't check the code (error $status). Try again."
    }
}

/** A plain sentence for a failed playback API call; never a raw HTML body. */
internal fun formatPlaybackApiError(status: Int, body: String): String {
    val v = runCatching { JioJson.parse(body) }.getOrNull() as? JsonObject
    if (v != null) {
        val code = (v["code"] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull
        val msg = JioJson.str(v["message"]) ?: ""
        if (code == 3012L || msg.lowercase().contains("no eligible plans")) {
            return SUBSCRIPTION_REQUIRED_MSG
        }
        if (msg.isNotEmpty()) return "JioTV playback unavailable ($status): $msg"
    }
    return when (status) {
        in 500..599 -> "JioTV's servers aren't responding right now (error $status). Try again in a minute."
        401, 403 -> "JioTV turned down this request (error $status). Try signing in to JioTV again."
        404 -> "This channel isn't available on JioTV right now."
        429 -> "JioTV is limiting requests right now. Wait a moment and try again."
        else -> "JioTV couldn't start this channel (error $status)${shortErrorBody(body)}"
    }
}

/** " (3012: No eligible plans)" from a refused JioTV reply, for the debug log. */
internal fun jioCode(r: JioResponse): String {
    if (r.ok) return ""
    val v = runCatching { JioJson.parse(r.body) }.getOrNull() as? JsonObject ?: return " (no JSON)"
    return " (${(v["code"] as? JsonPrimitive)?.content}: ${JioJson.str(v["message"]).orEmpty().take(120)})"
}

internal class JioResponse(val code: Int, val body: String, val setCookies: List<String>) {
    val ok: Boolean get() = code in 200..299
}

/** Runs [req] on the IO dispatcher; a network failure becomes a [JioException] saying [label]. */
internal suspend fun OkHttpClient.jioCall(req: Request, label: String): Result<JioResponse> =
    withContext(Dispatchers.IO) {
        try {
            newCall(req).execute().use { r ->
                Result.success(JioResponse(r.code, r.body.string(), r.headers("Set-Cookie")))
            }
        } catch (e: IOException) {
            Result.failure(JioException("$label: ${Http.describe(e)}.", e))
        }
    }

internal fun request(url: String, headers: Map<String, String>): Request.Builder =
    Request.Builder().url(url).apply { headers.forEach { (k, v) -> header(k, v) } }

internal fun jsonBody(json: JsonObject, contentType: String = "application/json"): RequestBody =
    json.toString().encodeToByteArray().toRequestBody(contentType.toMediaType())

/**
 * JioTV sign-in and token upkeep, ported from `JioTvClient` in `src/jiotv.rs`. Holds the current
 * credentials ([credentials]) and saves every change to [store]. All calls are safe from any
 * thread and never block the caller's dispatcher.
 */
class JioAuth(
    private val store: JioTokenStore,
    deviceId: String,
    client: OkHttpClient = Http.client,
    /** The device names this TV signs in with. */
    private val deviceName: String = "SM-G930F",
    private val productName: String = "SM-G930F",
    private val clockMs: () -> Long = System::currentTimeMillis,
) {
    internal val http: OkHttpClient = client.newBuilder().callTimeout(30, TimeUnit.SECONDS).build()

    private val state = MutableStateFlow(
        runCatching { store.load() }.getOrDefault(JioCredentials()).let {
            if (it.deviceId.isEmpty()) it.copy(deviceId = deviceId) else it
        },
    )

    /** The current credentials; empty tokens (but a device id) when signed out. */
    val credentials: StateFlow<JioCredentials> = state.asStateFlow()

    val isLoggedIn: Boolean get() = state.value.isLoggedIn

    @Volatile
    private var pending: PendingDeviceLimit? = null
    private val sessionRevoked = AtomicBoolean(false)

    /** One token refresh at a time: a second refresh with the same token could look like a revoked session. */
    private val refreshLock = Mutex()

    /** Serialises [ensureFreshTokens], so parallel callers don't each start a refresh. */
    private val ensureLock = Mutex()

    internal fun nowMs(): Long = clockMs()
    private fun nowSec(): Long = clockMs() / 1000

    /** True once after JioTV has rejected the session (show [SESSION_ENDED_MSG]). */
    fun takeSessionRevoked(): Boolean = sessionRevoked.getAndSet(false)

    private fun persist(c: JioCredentials): Result<Unit> = runCatching { store.save(c) }
        .map { state.value = c }
        .recoverCatching { throw JioException("Couldn't save the JioTV sign-in on this device.", it) }

    /** Forget rejected tokens locally (keeping the device id) and flag it for the UI. */
    private fun markSessionRevoked() {
        val cur = state.value
        if (!cur.isLoggedIn) return
        state.value = JioCredentials(deviceId = cur.deviceId)
        try {
            store.clear()
        } catch (_: Exception) {
            // The tokens are already gone from memory; a stale file is overwritten at the next sign-in.
        }
        sessionRevoked.set(true)
    }

    /** Ask JioTV whether this device is still signed in, by refreshing the access token. */
    suspend fun checkSession(): SessionCheck {
        val creds = state.value
        if (!creds.isLoggedIn) return SessionCheck.SignedOut
        if (creds.refreshToken.isEmpty()) return SessionCheck.Unreachable("No refresh token to verify with.")
        val r = refreshAccessToken()
        return when {
            r.isSuccess -> SessionCheck.Active
            state.value.isLoggedIn -> SessionCheck.Unreachable(r.exceptionOrNull()?.message ?: "Unknown error.")
            else -> SessionCheck.Revoked
        }
    }

    private fun loginHeaders(deviceId: String) = mapOf(
        "os" to "android",
        "devicetype" to "phone",
        "appname" to JioConst.APP_NAME,
        "appkey" to JioConst.APP_KEY,
        "deviceid" to deviceId,
        "versioncode" to JioConst.VERSION_CODE,
        "x-platform" to "androidmobile",
        "osversion" to "13",
        "user-agent" to JioConst.USER_AGENT_OKHTTP,
    )

    /** Ask JioTV to text an OTP to [phone] (10 digits get +91). */
    suspend fun sendOtp(phone: String): Result<Unit> {
        val deviceId = state.value.deviceId
        val body = buildJsonObject { put("number", formatPhoneB64(phone)) }
        val req = request(JioConst.SEND_OTP_URL, loginHeaders(deviceId)).post(jsonBody(body)).build()
        val resp = http.jioCall(req, "Couldn't send the OTP").getOrElse { return Result.failure(it) }
        // Mobile numbers start with 6 to 9; landline numbers can too.
        val kind = if (phone.firstOrNull() in '1'..'5') "landline" else "mobile or landline"
        DebugLog.add("send code ($kind number) -> ${resp.code}${jioCode(resp)}")
        return if (resp.ok) {
            Result.success(Unit)
        } else {
            Result.failure(JioException(signInError(true, resp.code, resp.body)))
        }
    }

    /** Check [otp]; on success the new credentials are saved and a session begun. */
    suspend fun verifyOtp(phone: String, otp: String): Result<VerifyOtpOutcome> {
        val deviceId = state.value.deviceId
        val payload = buildJsonObject {
            put("number", formatPhoneB64(phone))
            put("otp", otp.trim())
            putJsonObject("deviceInfo") {
                put("consumptionDeviceName", deviceName)
                putJsonObject("info") {
                    put("type", "android")
                    putJsonObject("platform") { put("name", productName) }
                    put("androidId", deviceId)
                }
            }
        }
        // v2 is what the JioTV app sends; v1 only when v2 is missing or down (a wrong code isn't retried).
        suspend fun verify(url: String) =
            http.jioCall(request(url, loginHeaders(deviceId)).post(jsonBody(payload)).build(), "Couldn't check the OTP")
        var resp = verify(JioConst.VERIFY_OTP_V2_URL).getOrElse { return Result.failure(it) }
        var signInV = 2
        if (isMissingOrDown(resp.code)) {
            resp = verify(JioConst.VERIFY_OTP_V1_URL).getOrElse { return Result.failure(it) }
            signInV = 1
        }
        DebugLog.add("sign-in v$signInV -> ${resp.code}${jioCode(resp)}")
        if (!resp.ok) {
            return Result.failure(JioException(signInError(false, resp.code, resp.body)))
        }
        val root = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
            ?: return Result.failure(JioException("JioTV sent an unreadable reply to the OTP."))
        val d = root["data"] as? JsonObject ?: root
        val user = (d["sessionAttributes"] as? JsonObject)?.get("user") as? JsonObject

        val tempToken = JioJson.str(d["tempToken"]).orEmpty()
        if (tempToken.isNotEmpty()) {
            pending = PendingDeviceLimit(
                tempToken = tempToken,
                lbCookie = JioJson.str(d["lbCookie"]) ?: "1",
                uniqueId = JioJson.str(user?.get("unique")).orEmpty(),
                subscriberId = JioJson.str(user?.get("subscriberId")).orEmpty(),
                uid = JioJson.str(user?.get("uid")).orEmpty(),
            )
            return Result.success(VerifyOtpOutcome.DeviceLimit)
        }

        val authToken = JioJson.str(d["authToken"]).orEmpty()
        val ssoToken = JioJson.str(d["ssoToken"]).orEmpty()
        if (authToken.isEmpty() || ssoToken.isEmpty()) {
            return Result.failure(JioException("Invalid OTP or missing session tokens in Jio response"))
        }
        val now = nowSec()
        val creds = JioCredentials(
            ssoToken = ssoToken,
            uniqueId = JioJson.str(user?.get("unique")).orEmpty(),
            crm = JioJson.str(user?.get("subscriberId")).orEmpty(),
            uid = JioJson.str(user?.get("uid")).orEmpty(),
            accessToken = authToken,
            refreshToken = JioJson.str(d["refreshToken"]).orEmpty(),
            lbCookie = JioJson.str(d["lbCookie"]) ?: "1",
            deviceId = deviceId,
            lastTokenRefreshTs = now,
            lastSsoRefreshTs = now,
            signInV = signInV,
        )
        DebugLog.add("account type: ${accountType(authToken) ?: "unknown"}")
        persist(creds).getOrElse { return Result.failure(it) }
        beginSession()
        return Result.success(VerifyOtpOutcome.Success(creds))
    }

    /** After [VerifyOtpOutcome.DeviceLimit]: sign out every other device and finish signing in here. */
    suspend fun expireOtherDevicesAndFinish(): Result<JioCredentials> {
        val p = pending ?: return Result.failure(JioException("No pending device-limit sign-in found."))
        val deviceId = state.value.deviceId
        val headers = mapOf(
            "x-platform" to "androidmobile",
            "temptoken" to p.tempToken,
            "user-agent" to JioConst.USER_AGENT_OKHTTP,
        )
        val body = buildJsonObject {
            put("appName", JioConst.APP_NAME)
            put("deviceId", deviceId)
        }
        val req = request(JioConst.EXPIRE_ALL_USERS_URL, headers).post(jsonBody(body)).build()
        val resp = http.jioCall(req, "Couldn't sign out the other devices").getOrElse { return Result.failure(it) }
        val root = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
            ?: return Result.failure(JioException("Unexpected reply from Jio (${resp.code})"))
        val d = root["data"] as? JsonObject ?: root
        val ssoToken = JioJson.str(d["ssoToken"]).orEmpty()
        val accessToken = JioJson.str(d["authToken"]).orEmpty()
        val refreshToken = JioJson.str(d["refreshToken"]).orEmpty()
        if (!resp.ok || ssoToken.isEmpty() || accessToken.isEmpty()) {
            val msg = JioJson.str(root["message"]) ?: "Could not log out other devices"
            return Result.failure(JioException("$msg (${resp.code})"))
        }
        pending = null
        if (p.uniqueId.isEmpty() || p.subscriberId.isEmpty()) {
            return Result.failure(
                JioException("Other devices were logged out. Request a fresh OTP to finish signing in."),
            )
        }
        val now = nowSec()
        val creds = JioCredentials(
            ssoToken = ssoToken,
            uniqueId = p.uniqueId,
            crm = p.subscriberId,
            uid = p.uid,
            accessToken = accessToken,
            refreshToken = refreshToken,
            lbCookie = p.lbCookie,
            deviceId = deviceId,
            lastTokenRefreshTs = now,
            lastSsoRefreshTs = now,
            signInV = 2, // the tokens come from v2/expireallusers
        )
        DebugLog.add("signed out other devices; account type: ${accountType(accessToken) ?: "unknown"}")
        persist(creds).getOrElse { return Result.failure(it) }
        beginSession()
        return Result.success(creds)
    }

    /** Tell JioTV (best effort) and forget the tokens, keeping the device id. */
    suspend fun logout(): Result<Unit> {
        val creds = state.value
        if (creds.refreshToken.isNotEmpty()) {
            val headers = mapOf(
                "devicetype" to "phone",
                "versioncode" to JioConst.VERSION_CODE,
                "os" to "android",
                "accessToken" to creds.accessToken,
                "uniqueid" to creds.uniqueId,
                "user-agent" to JioConst.USER_AGENT_OKHTTP,
            ).filterValues { JioPlayback.isHeaderSafe(it) }
            val body = buildJsonObject {
                put("appName", JioConst.APP_NAME)
                put("deviceId", creds.deviceId)
                put("refreshToken", creds.refreshToken)
            }
            val req = request(JioConst.LOGOUT_URL, headers).post(jsonBody(body, JSON_UTF8)).build()
            http.jioCall(req, "Logout")
        }
        val cleared = runCatching { store.clear() }
        state.value = JioCredentials(deviceId = creds.deviceId)
        return cleared.recoverCatching { throw JioException("Couldn't remove the JioTV sign-in from this device.", it) }
    }

    /**
     * Refresh the access and SSO tokens when they are about to expire. Never fails. Does nothing
     * for a v2 sign-in: as the JioTV app does, those are renewed only when JioTV answers 419.
     */
    suspend fun ensureFreshTokens() = ensureLock.withLock {
        val creds = state.value
        if (!creds.isLoggedIn || creds.signInV >= 2) return@withLock
        val now = nowSec()
        val needAccess = creds.refreshToken.isNotEmpty() &&
            (jwtExp(creds.accessToken)?.let { it <= now + 60 } ?: (now - creds.lastTokenRefreshTs >= 6000))
        if (needAccess) refreshAccessToken()
        val needSso = creds.uniqueId.isNotEmpty() &&
            (jwtExp(creds.ssoToken)?.let { it <= now + 120 } ?: (now - creds.lastSsoRefreshTs >= 20 * 3600))
        if (needSso) refreshSsoToken()
    }

    suspend fun refreshAccessToken(): Result<Unit> {
        val started = nowSec()
        return refreshLock.withLock {
            val creds = state.value
            if (creds.refreshToken.isEmpty()) return@withLock Result.failure(JioException("Not signed in to JioTV."))
            // Another call refreshed while this one waited: that already proved the session works.
            if (creds.lastTokenRefreshTs >= started) return@withLock Result.success(Unit)

            val body = buildJsonObject {
                put("appName", JioConst.APP_NAME)
                put("deviceId", creds.deviceId)
                put("refreshToken", creds.refreshToken)
            }
            suspend fun send(v2: Boolean): Result<JioResponse> {
                val headers = buildMap {
                    put("devicetype", "phone")
                    put("versionCode", JioConst.VERSION_CODE)
                    put("os", "android")
                    put("user-agent", JioConst.USER_AGENT_OKHTTP)
                    put("accesstoken", creds.accessToken)
                    if (v2) put("uniqueId", creds.uniqueId)
                }.filterValues { JioPlayback.isHeaderSafe(it) }
                val url = if (v2) JioConst.REFRESH_ACCESS_TOKEN_V2_URL else JioConst.REFRESH_ACCESS_TOKEN_URL
                val req = request(url, headers).post(jsonBody(body, if (v2) "application/json" else JSON_UTF8)).build()
                return http.jioCall(req, "Couldn't renew the JioTV sign-in")
            }
            // Tokens from a v2 sign-in are renewed through v2, as the JioTV app does; older ones through
            // v1, as always. The other one is a fallback of which only success counts: whether the
            // session is gone is judged by the first reply.
            val v2First = creds.signInV >= 2
            var resp = send(v2First).getOrElse { return@withLock Result.failure(it) }
            DebugLog.add("token refresh ${if (v2First) "v2" else "v1"} -> ${resp.code}${jioCode(resp)}")
            if (if (v2First) isMissingOrDown(resp.code) else !resp.ok) {
                send(!v2First).getOrNull()?.takeIf { it.ok }?.let { resp = it }
            }
            if (!resp.ok) {
                // Only if the token JioTV refused is still ours (not replaced by a parallel refresh).
                val stillCurrent = state.value.refreshToken == creds.refreshToken
                if (stillCurrent && isSessionRejection(resp.code, resp.body)) markSessionRevoked()
                return@withLock Result.failure(JioException("JioTV didn't renew the sign-in (error ${resp.code})."))
            }
            val v = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
                ?: return@withLock Result.failure(JioException("JioTV sent an unreadable token reply."))
            val d = v["data"] as? JsonObject ?: v
            val newAt = JioJson.str(d["authToken"]).orEmpty()
            if (newAt.isEmpty()) return@withLock Result.failure(JioException("authToken missing in refresh response"))
            val rt = JioJson.str(d["refreshToken"]).orEmpty()
            persist(
                creds.copy(
                    accessToken = newAt,
                    refreshToken = rt.ifEmpty { creds.refreshToken },
                    lastTokenRefreshTs = nowSec(),
                ),
            )
        }
    }

    suspend fun refreshSsoToken(): Result<Unit> {
        val creds = state.value
        if (creds.ssoToken.isEmpty() || creds.uniqueId.isEmpty()) {
            return Result.failure(JioException("Missing ssoToken or uniqueId"))
        }
        val headers = mapOf(
            "devicetype" to "phone",
            "versionCode" to JioConst.VERSION_CODE,
            "os" to "android",
            "user-agent" to JioConst.USER_AGENT_OKHTTP,
            "ssoToken" to creds.ssoToken,
            "uniqueid" to creds.uniqueId,
            "deviceid" to creds.deviceId,
        ).filterValues { JioPlayback.isHeaderSafe(it) }
        val req = request(JioConst.REFRESH_SSO_TOKEN_URL, headers).get().build()
        val resp = http.jioCall(req, "Couldn't renew the JioTV sign-in").getOrElse { return Result.failure(it) }
        if (!resp.ok) {
            val stillCurrent = state.value.ssoToken == creds.ssoToken
            if (stillCurrent && isSessionRejection(resp.code, resp.body)) markSessionRevoked()
            return Result.failure(JioException("JioTV didn't renew the sign-in (error ${resp.code})."))
        }
        val v = runCatching { JioJson.parse(resp.body) }.getOrNull() as? JsonObject
            ?: return Result.failure(JioException("JioTV sent an unreadable token reply."))
        val newSso = JioJson.str(v["ssoToken"]).orEmpty()
        if (newSso.isEmpty()) return Result.failure(JioException("ssoToken missing in refresh response"))
        // Re-read: an access-token refresh may have landed meanwhile.
        return persist(state.value.copy(ssoToken = newSso, lastSsoRefreshTs = nowSec()))
    }

    /** Tell JioTV a session started (retried once after a token refresh on 419). */
    suspend fun beginSession(): Result<Unit> {
        val creds = state.value
        if (!creds.isLoggedIn) return Result.success(Unit)
        val resp = http.jioCall(
            request(JioConst.BEGIN_SESSION_URL, JioPlayback.authHeaders(creds)).get().build(),
            "Couldn't start a JioTV session",
        ).getOrElse { return Result.failure(it) }
        if (resp.code == 419 && refreshAccessToken().isSuccess) {
            http.jioCall(request(JioConst.BEGIN_SESSION_URL, JioPlayback.authHeaders(state.value)).get().build(), "")
        }
        return Result.success(Unit)
    }

    internal companion object {
        const val JSON_UTF8 = "application/json; charset=utf-8"

        /**
         * The 10 digits of a typed Jio mobile or JioFiber landline number: without a leading 0 or
         * country code. A number starting with 91 keeps an 11th digit until the 12th shows that
         * the 91 was the country code.
         */
        fun phoneDigits(typed: String): String {
            val d = typed.filter { it in '0'..'9' }.trimStart('0')
            return if (d.startsWith("91") && d.length >= 12) d.drop(2).take(10) else d.take(if (d.startsWith("91")) 11 else 10)
        }

        /** `userType` in an access token ("jio", "nonjio"…), as the JioTV app reads it. */
        fun accountType(token: String): String? {
            val payload = token.split('.').getOrNull(1)?.decodeBase64()?.utf8() ?: return null
            fun find(v: JsonObject): String? =
                JioJson.str(v["userType"]) ?: v.values.firstNotNullOfOrNull { (it as? JsonObject)?.let(::find) }
            return (runCatching { JioJson.parse(payload) }.getOrNull() as? JsonObject)?.let(::find)
        }

        /** Base64 of the phone number; 10 bare digits become +91 numbers. */
        fun formatPhoneB64(phone: String): String {
            val t = phone.trim()
            val normalized = if (!t.startsWith('+') && t.length == 10 && t.all { it in '0'..'9' }) "+91$t" else t
            return normalized.encodeUtf8().base64()
        }

        /** The `exp` claim of a JWT, if [token] is one. */
        fun jwtExp(token: String): Long? {
            val payload = token.split('.').getOrNull(1) ?: return null
            val decoded = payload.decodeBase64()?.utf8() ?: return null
            val obj = runCatching { JioJson.parse(decoded) }.getOrNull() as? JsonObject ?: return null
            return (obj["exp"] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull
        }
    }
}
