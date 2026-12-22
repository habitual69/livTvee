package dev.livtvee.tv.core

import java.io.BufferedInputStream
import java.io.ByteArrayInputStream
import java.io.File
import java.io.Reader
import java.util.zip.GZIPInputStream

/** 64-bit FNV-1a as 16 hex digits; the same ids as the desktop app (`fnv_hex` in iptv.rs). */
fun fnvHex(s: String): String {
    var h = -0x340d631b7bdddcdbL // 0xcbf29ce484222325
    for (b in s.toByteArray(Charsets.UTF_8)) {
        h = h xor (b.toLong() and 0xff)
        h *= 0x100000001b3L
    }
    return "%016x".format(h)
}

fun isGzip(bytes: ByteArray): Boolean =
    bytes.size >= 2 && bytes[0] == 0x1f.toByte() && bytes[1] == 0x8b.toByte()

/** Un-gzips when the bytes start with the gzip magic number, else returns them as they are. */
fun maybeGunzip(bytes: ByteArray): ByteArray =
    if (isGzip(bytes)) GZIPInputStream(ByteArrayInputStream(bytes)).use { it.readBytes() } else bytes

/** Opens [file] as UTF-8 text, un-gzipping on the fly when it is compressed. */
fun openMaybeGzip(file: File): Reader {
    val input = BufferedInputStream(file.inputStream(), 64 * 1024)
    input.mark(2)
    val gz = input.read() == 0x1f && input.read() == 0x8b
    input.reset()
    val stream = if (gz) GZIPInputStream(input, 64 * 1024) else input
    return stream.reader(Charsets.UTF_8)
}
