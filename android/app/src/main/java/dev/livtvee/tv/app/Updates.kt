package dev.livtvee.tv.app

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import androidx.core.net.toUri
import dev.livtvee.tv.core.AppJson
import dev.livtvee.tv.core.Http
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

/** A newer release on GitHub with an Android TV APK. */
data class UpdateInfo(
    val version: String,
    val apkUrl: String,
    val apkName: String,
    val sizeBytes: Long,
    /** The release's `.sha256` file for the APK, when it has one. */
    val checksumUrl: String?,
)

/**
 * In-app updates from GitHub Releases: the release workflow publishes
 * `livtvee-vX.Y.Z-android-tv.apk` with a `.sha256` beside it. The APK is downloaded, checked
 * against that checksum and handed to Android's installer, which also refuses an APK that isn't
 * signed with the same key as the installed app.
 */
object Updates {
    const val LATEST_URL = "https://api.github.com/repos/habitual69/livTvee/releases/latest"
    private const val APK_SUFFIX = "-android-tv.apk"

    /** The newest release if it is newer than [current], else null. Network errors throw. */
    suspend fun check(current: String): UpdateInfo? {
        val body = Http.getBytes(
            LATEST_URL,
            mapOf("Accept" to "application/vnd.github+json", "User-Agent" to "livTvee-android-tv"),
            timeoutSeconds = 20,
        ).toString(Charsets.UTF_8)
        return parseLatest(body)?.takeIf { isNewer(it.version, current) }
    }

    /** The APK in a `releases/latest` reply; null for drafts, pre-releases or no APK. */
    fun parseLatest(json: String): UpdateInfo? {
        val o = runCatching { AppJson.parseToJsonElement(json).jsonObject }.getOrNull() ?: return null
        if (o.bool("draft") || o.bool("prerelease")) return null
        val tag = o.str("tag_name") ?: return null
        val assets = o["assets"]?.runCatching { jsonArray.map { it.jsonObject } }?.getOrNull().orEmpty()
        val apk = assets.firstOrNull { it.str("name")?.endsWith(APK_SUFFIX) == true } ?: return null
        val apkName = apk.str("name") ?: return null
        val url = apk.str("browser_download_url") ?: return null
        val sum = assets.firstOrNull { it.str("name") == "$apkName.sha256" }?.str("browser_download_url")
        return UpdateInfo(tag.removePrefix("v"), url, apkName, apk["size"]?.jsonPrimitive?.longOrNull ?: 0, sum)
    }

    /** True when [candidate] ("0.3.0", "v0.3.0") is a higher version than [current]. */
    fun isNewer(candidate: String, current: String): Boolean {
        val a = parts(candidate)
        val b = parts(current)
        if (a.isEmpty() || b.isEmpty()) return false
        for (i in 0 until maxOf(a.size, b.size)) {
            val x = a.getOrElse(i) { 0 }
            val y = b.getOrElse(i) { 0 }
            if (x != y) return x > y
        }
        return false
    }

    private fun parts(v: String): List<Int> =
        v.trim().removePrefix("v").substringBefore('-').substringBefore('+').split('.').map { it.toIntOrNull() ?: return emptyList() }

    /** The hash in a `sha256sum` line ("<64 hex>  name"), lower case. */
    fun parseChecksum(text: String): String? =
        text.trim().split(Regex("\\s+")).firstOrNull()?.lowercase()?.takeIf { it.matches(Regex("[0-9a-f]{64}")) }

    /** Downloads the APK into the app's cache, reporting 0..1, and checks its SHA-256. */
    suspend fun download(info: UpdateInfo, cacheDir: File, onProgress: (Float) -> Unit): File = withContext(Dispatchers.IO) {
        val dir = File(cacheDir, "updates").apply { mkdirs() }
        dir.listFiles()?.forEach { it.delete() }
        val expected = info.checksumUrl?.let { parseChecksum(Http.getBytes(it, timeoutSeconds = 30).toString(Charsets.UTF_8)) }
        val file = File(dir, info.apkName)
        val digest = MessageDigest.getInstance("SHA-256")
        val req = Request.Builder().url(info.apkUrl).header("User-Agent", "livTvee-android-tv").build()
        Http.client.newBuilder().callTimeout(10, TimeUnit.MINUTES).build().newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) throw Http.HttpError(resp.code, "HTTP ${resp.code}")
            val total = resp.body.contentLength().takeIf { it > 0 } ?: info.sizeBytes
            var done = 0L
            var lastReport = -1
            file.outputStream().use { out ->
                resp.body.byteStream().use { input ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        digest.update(buf, 0, n)
                        done += n
                        if (total > 0) {
                            val pct = (done * 100 / total).toInt()
                            if (pct != lastReport) {
                                lastReport = pct
                                onProgress(pct / 100f)
                            }
                        }
                    }
                }
            }
        }
        val actual = digest.digest().joinToString("") { "%02x".format(it) }
        if (expected != null && expected != actual) {
            file.delete()
            throw IOException("The download was damaged. Try again.")
        }
        file
    }

    enum class InstallStart { Opened, NeedsPermission, Unsupported }

    /**
     * Opens Android's installer for [apk]. Android 8+ first needs the user to let livTvee install
     * apps: that opens the system screen for it, and the user presses Update again afterwards.
     */
    fun install(ctx: Context, apk: File): InstallStart {
        if (Build.VERSION.SDK_INT >= 26 && !ctx.packageManager.canRequestPackageInstalls()) {
            val ask = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:${ctx.packageName}".toUri())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            return try {
                ctx.startActivity(ask)
                InstallStart.NeedsPermission
            } catch (_: ActivityNotFoundException) {
                InstallStart.Unsupported
            }
        }
        val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", apk)
        val open = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            ctx.startActivity(open)
            InstallStart.Opened
        } catch (_: ActivityNotFoundException) {
            InstallStart.Unsupported
        }
    }

    private fun JsonObject.str(key: String): String? = runCatching { this[key]?.jsonPrimitive?.content }.getOrNull()
    private fun JsonObject.bool(key: String): Boolean = runCatching { this[key]?.jsonPrimitive?.booleanOrNull }.getOrNull() == true
}
