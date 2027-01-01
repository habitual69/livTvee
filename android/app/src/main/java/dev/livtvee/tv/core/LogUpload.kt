package dev.livtvee.tv.core

import dev.livtvee.tv.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.FormBody
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request

/**
 * Temporary, for JioTV test builds: sends the [DebugLog] to the developer as an answer to a
 * Google Form, which needs no key and only its owner can read. The form's pre-filled link is
 * `livtvee.logForm` in `local.properties`; without it (every other build) this does nothing.
 */
object LogUpload {
    /** A cell of the form's spreadsheet holds 50,000 characters. */
    private const val MAX_CHARS = 40_000

    val ready: Boolean = BuildConfig.DEBUG && request(BuildConfig.LOG_FORM, "") != null

    /** Sends the log as it is now. Best effort: a failure only goes to the log itself. */
    suspend fun send() {
        val req = request(BuildConfig.LOG_FORM, DebugLog.text().takeLast(MAX_CHARS)) ?: return
        val error = withContext(Dispatchers.IO) {
            runCatching {
                Http.client.newCall(req).execute().use {
                    when {
                        !it.isSuccessful -> "${it.code}"
                        // A form for signed-in people only sends us to Google's sign-in page.
                        it.request.url.host != req.url.host -> "the form asks for a sign-in"
                        else -> null
                    }
                }
            }.getOrElse { Http.describe(it) }
        }
        if (error != null) DebugLog.add("log upload failed: $error")
    }

    /** The answer [text] to the question named in a pre-filled link (`…/viewform?entry.123=x`). */
    internal fun request(link: String, text: String): Request? {
        val url = link.toHttpUrlOrNull() ?: return null
        val question = url.queryParameterNames.firstOrNull { it.startsWith("entry.") } ?: return null
        if (url.pathSegments.last() != "viewform") return null
        val answerTo = url.newBuilder().query(null).setPathSegment(url.pathSize - 1, "formResponse").build()
        return Request.Builder().url(answerTo).post(FormBody.Builder().add(question, text).build()).build()
    }
}
