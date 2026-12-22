package dev.livtvee.tv.core

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit

/** One shared HTTP client: connection pooling and HTTP/2 for every provider. */
object Http {
    val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .followRedirects(true)
        .followSslRedirects(true)
        .build()

    class HttpError(val code: Int, message: String) : IOException(message)

    /** GET [url] and return the body; a non-2xx status throws [HttpError]. */
    suspend fun getBytes(
        url: String,
        headers: Map<String, String> = emptyMap(),
        timeoutSeconds: Long = 60,
    ): ByteArray = withContext(Dispatchers.IO) {
        val req = Request.Builder().url(url).apply { headers.forEach { (k, v) -> header(k, v) } }.build()
        val call = client.newBuilder().callTimeout(timeoutSeconds, TimeUnit.SECONDS).build().newCall(req)
        call.execute().use { resp ->
            if (!resp.isSuccessful) throw HttpError(resp.code, "HTTP ${resp.code}")
            resp.body.bytes()
        }
    }

    /**
     * Where [url] ends up after redirects (Samsung's jmp2.uk links), so the stream type can be
     * read from the real URL. Falls back to [url] on any error.
     */
    suspend fun finalUrl(url: String, headers: Map<String, String>): String = withContext(Dispatchers.IO) {
        try {
            val req = Request.Builder().url(url).apply { headers.forEach { (k, v) -> header(k, v) } }.build()
            client.newBuilder().callTimeout(15, TimeUnit.SECONDS).build().newCall(req).execute().use { it.request.url.toString() }
        } catch (_: Exception) {
            url
        }
    }

    /** Content-Length from a HEAD request, if the server says. */
    suspend fun remoteSize(url: String): Long? = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder().url(url).head().build()
            client.newBuilder().callTimeout(20, TimeUnit.SECONDS).build().newCall(req).execute().use { resp ->
                resp.header("Content-Length")?.toLongOrNull()
            }
        }.getOrNull()
    }

    /**
     * Read [file] when it is younger than [ttlMs]; otherwise download [url] into it, falling back
     * to the stale copy when the download fails (`cached_download` in iptv.rs).
     */
    suspend fun cachedDownload(file: File, url: String, ttlMs: Long, timeoutSeconds: Long = 120): ByteArray =
        withContext(Dispatchers.IO) {
            val age = if (file.exists()) System.currentTimeMillis() - file.lastModified() else Long.MAX_VALUE
            if (age in 0 until ttlMs) {
                try {
                    return@withContext file.readBytes()
                } catch (_: IOException) {
                    // Unreadable cache: download again below.
                }
            }
            try {
                val bytes = getBytes(url, timeoutSeconds = timeoutSeconds)
                file.parentFile?.mkdirs()
                val tmp = File(file.path + ".tmp")
                tmp.writeBytes(bytes)
                if (!tmp.renameTo(file)) {
                    file.delete()
                    tmp.renameTo(file)
                }
                bytes
            } catch (e: IOException) {
                if (file.exists()) file.readBytes() else throw e
            }
        }

    /**
     * Like [cachedDownload], but streams to disk and returns the file, so large guides never sit
     * in memory. A failed download falls back to a stale copy.
     */
    suspend fun cachedFile(file: File, url: String, ttlMs: Long, timeoutSeconds: Long = 180): File =
        withContext(Dispatchers.IO) {
            val age = if (file.exists()) System.currentTimeMillis() - file.lastModified() else Long.MAX_VALUE
            if (age in 0 until ttlMs) return@withContext file
            try {
                downloadTo(url, file, timeoutSeconds)
                file
            } catch (e: IOException) {
                if (file.exists()) file else throw e
            }
        }

    /** Streams [url] into [file] through a temporary file. */
    suspend fun downloadTo(url: String, file: File, timeoutSeconds: Long = 180, headers: Map<String, String> = emptyMap()) =
        withContext(Dispatchers.IO) {
            val req = Request.Builder().url(url).apply { headers.forEach { (k, v) -> header(k, v) } }.build()
            client.newBuilder().callTimeout(timeoutSeconds, TimeUnit.SECONDS).build().newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) throw HttpError(resp.code, "HTTP ${resp.code}")
                file.parentFile?.mkdirs()
                val tmp = File(file.path + ".tmp")
                tmp.outputStream().use { out -> resp.body.byteStream().copyTo(out) }
                if (!tmp.renameTo(file)) {
                    file.delete()
                    tmp.renameTo(file)
                }
            }
        }

    /** A guide or playlist as a text stream: downloaded to [cacheFile] first when it's a URL. */
    suspend fun openSource(src: String, cacheFile: File, ttlMs: Long = 0): java.io.Reader {
        val s = src.trim()
        val file = if (s.startsWith("http://") || s.startsWith("https://")) {
            cachedFile(cacheFile, s, ttlMs)
        } else {
            File(s.removePrefix("file://"))
        }
        return openMaybeGzip(file)
    }

    /** Fetch a URL or read a local file, un-gzipping when needed (`load_bytes` in iptv.rs). */
    suspend fun loadBytes(src: String): ByteArray {
        val s = src.trim()
        val raw = if (s.startsWith("http://") || s.startsWith("https://")) {
            getBytes(s)
        } else {
            val path = s.removePrefix("file://")
            withContext(Dispatchers.IO) { File(path).readBytes() }
        }
        return maybeGunzip(raw)
    }

    /** Short, plain error text for the user. */
    fun describe(e: Throwable): String = when (e) {
        is HttpError -> "the server answered ${e.code}"
        is java.net.UnknownHostException -> "no internet connection"
        is java.net.SocketTimeoutException -> "the server took too long to answer"
        is IOException -> "network error"
        else -> e.message ?: "unexpected error"
    }
}
