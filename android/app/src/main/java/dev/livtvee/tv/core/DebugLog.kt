package dev.livtvee.tv.core

import dev.livtvee.tv.BuildConfig
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.concurrent.thread
import kotlin.random.Random

/**
 * What a tester can send back from a debug build: the last JioTV requests and player errors,
 * with everything private taken out ([clean]). Release builds keep nothing.
 */
object DebugLog {
    private const val MAX_LINES = 400
    private val lines = ArrayDeque<String>()

    /** Also gets every line (logcat in the app; nothing in unit tests). */
    var sink: (String) -> Unit = {}

    fun add(text: String) {
        val line = clean(text)
        sink(line)
        if (!BuildConfig.DEBUG) return
        val time = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
        synchronized(lines) {
            lines.addLast("$time  $line")
            while (lines.size > MAX_LINES) lines.removeFirst()
        }
    }

    fun text(): String = synchronized(lines) { lines.joinToString("\n") }

    /** [text] without URL queries (stream tokens), long opaque strings (sign-in tokens) and phone or account numbers. */
    internal fun clean(text: String): String = text
        .replace(Regex("""\?[^\s"']+"""), "?…")
        .replace(Regex("""eyJ[\w\-.=]+"""), "…")
        .replace(Regex("""\b(?=\w*\d)(?=\w*[A-Za-z])[\w\-]{20,}\b"""), "…")
        .replace(Regex("""\+?\b\d{10,}\b"""), "#")
}

/**
 * Serves the log to a phone on the same network, for TVs with no app to share it with. Runs only
 * while the Send log screen is open, and only answers the address shown there (it ends in a
 * random code).
 */
class LogServer(private val text: () -> String) {
    private val path = "/" + Random.nextInt(1000, 10_000)
    private val socket: ServerSocket? =
        runCatching { ServerSocket(PORT) }.recoverCatching { ServerSocket(0) }.getOrNull()

    /** What to open on the phone, or null when this device has no local network address. */
    val address: String? = socket?.let { s -> localIp()?.let { "http://$it:${s.localPort}$path" } }

    init {
        socket?.let { s ->
            thread(isDaemon = true, name = "log-server") {
                while (!s.isClosed) runCatching { s.accept().use(::answer) }
            }
        }
    }

    fun close() {
        runCatching { socket?.close() }
    }

    private fun answer(c: Socket) {
        c.soTimeout = 5_000
        val target = c.getInputStream().bufferedReader().readLine()?.split(' ')?.getOrNull(1)
        val (status, type, body) = when (target) {
            path -> Triple("200 OK", "text/html", page())
            "$path/livtvee-log.txt" -> Triple("200 OK", "text/plain", text())
            else -> Triple("404 Not Found", "text/plain", "Not found")
        }
        val bytes = body.toByteArray()
        val head = "HTTP/1.1 $status\r\nContent-Type: $type; charset=utf-8\r\nContent-Length: ${bytes.size}\r\n" +
            "Cache-Control: no-store\r\nConnection: close\r\n\r\n"
        c.getOutputStream().apply {
            write(head.toByteArray())
            write(bytes)
            flush()
        }
    }

    private fun page(): String {
        val log = text().replace("&", "&amp;").replace("<", "&lt;")
        return """<!doctype html><html lang="en"><meta name="viewport" content="width=device-width"><title>livTvee log</title>
            <body style="font:16px sans-serif;margin:20px;background:#0c0c10;color:#f5f5f7">
            <p><a style="color:#7ab8ff;font-size:20px" download="livtvee-log.txt" href="$path/livtvee-log.txt">Download the log</a>,
            then send the file to the developer.</p>
            <pre style="white-space:pre-wrap;font-size:12px">$log</pre></body></html>"""
    }

    private companion object {
        const val PORT = 8787

        fun localIp(): String? = runCatching {
            NetworkInterface.getNetworkInterfaces().asSequence()
                .filter { it.isUp && !it.isLoopback }
                .flatMap { it.inetAddresses.asSequence() }
                .firstOrNull { it is Inet4Address && it.isSiteLocalAddress }?.hostAddress
        }.getOrNull()
    }
}
