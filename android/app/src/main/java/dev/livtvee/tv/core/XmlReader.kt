package dev.livtvee.tv.core

import java.io.Reader

/**
 * A small streaming XML reader: enough for XMLTV (elements, attributes, text, CDATA, comments,
 * DOCTYPE and the standard entities). It never holds the whole document, so 100 MB guides fit.
 */
class XmlReader(private val input: Reader) {
    enum class Event { START, END, TEXT, EOF }

    var event: Event = Event.EOF
        private set
    var name: String = ""
        private set
    var text: String = ""
        private set
    val attributes: MutableMap<String, String> = HashMap()

    private val buf = CharArray(64 * 1024)
    private var len = 0
    private var pos = 0
    private var pendingEnd: String? = null

    private fun peek(): Int {
        if (pos >= len) {
            len = input.read(buf, 0, buf.size)
            pos = 0
            if (len <= 0) {
                len = 0
                return -1
            }
        }
        return buf[pos].code
    }

    private fun read(): Int = peek().also { if (it >= 0) pos++ }

    /** Reads up to (and drops) [end]; returns what came before it. */
    private fun readUntil(end: String): String {
        val sb = StringBuilder()
        while (true) {
            val c = read()
            if (c < 0) return sb.toString()
            sb.append(c.toChar())
            if (sb.length >= end.length && sb.endsWith(end)) {
                sb.setLength(sb.length - end.length)
                return sb.toString()
            }
        }
    }

    fun next(): Event {
        pendingEnd?.let {
            pendingEnd = null
            name = it
            event = Event.END
            return event
        }
        while (true) {
            val c = peek()
            if (c < 0) {
                event = Event.EOF
                return event
            }
            if (c != '<'.code) {
                val raw = StringBuilder()
                while (peek().let { it >= 0 && it != '<'.code }) raw.append(read().toChar())
                text = decodeEntities(raw.toString())
                event = Event.TEXT
                return event
            }
            read() // '<'
            when (peek()) {
                '?'.code -> readUntil("?>")
                '!'.code -> {
                    read()
                    if (peek() == '-'.code) {
                        readUntil("-->")
                    } else if (peek() == '['.code) {
                        readUntil("CDATA[") // consumes "[CDATA["
                        text = readUntil("]]>")
                        event = Event.TEXT
                        return event
                    } else {
                        skipDeclaration()
                    }
                }
                '/'.code -> {
                    read()
                    name = readUntil(">").trim()
                    event = Event.END
                    return event
                }
                else -> {
                    readStartTag()
                    event = Event.START
                    return event
                }
            }
        }
    }

    /** Skips `<!DOCTYPE …>`, including an internal subset in brackets. */
    private fun skipDeclaration() {
        var depth = 0
        while (true) {
            val c = read()
            if (c < 0) return
            when (c.toChar()) {
                '[' -> depth++
                ']' -> depth--
                '>' -> if (depth <= 0) return
            }
        }
    }

    private fun readStartTag() {
        attributes.clear()
        val sb = StringBuilder()
        while (peek().let { it >= 0 && !it.toChar().isWhitespace() && it != '>'.code && it != '/'.code }) {
            sb.append(read().toChar())
        }
        name = sb.toString()
        while (true) {
            while (peek().let { it >= 0 && it.toChar().isWhitespace() }) read()
            val c = read()
            when {
                c < 0 || c == '>'.code -> return
                c == '/'.code -> {
                    readUntil(">")
                    pendingEnd = name
                    return
                }
                else -> {
                    val key = StringBuilder().append(c.toChar())
                    while (peek().let { it >= 0 && it != '='.code && it != '>'.code && !it.toChar().isWhitespace() }) {
                        key.append(read().toChar())
                    }
                    while (peek().let { it >= 0 && it.toChar().isWhitespace() }) read()
                    if (peek() != '='.code) {
                        attributes[key.toString()] = ""
                        continue
                    }
                    read()
                    while (peek().let { it >= 0 && it.toChar().isWhitespace() }) read()
                    val quote = read()
                    val value = if (quote == '"'.code || quote == '\''.code) {
                        readUntil(quote.toChar().toString())
                    } else {
                        ""
                    }
                    attributes[key.toString()] = decodeEntities(value)
                }
            }
        }
    }

    /** Collects the text inside the current element and moves past its end tag. */
    fun readElementText(): String {
        val element = name
        val sb = StringBuilder()
        var depth = 1
        while (depth > 0) {
            when (next()) {
                Event.TEXT -> sb.append(text)
                Event.START -> depth++
                Event.END -> depth--
                Event.EOF -> break
            }
        }
        if (depth == 0) name = element
        return sb.toString()
    }

    /** Skips everything inside the current element, through its end tag. */
    fun skipElement() {
        var depth = 1
        while (depth > 0) {
            when (next()) {
                Event.START -> depth++
                Event.END -> depth--
                Event.EOF -> return
                Event.TEXT -> {}
            }
        }
    }

    companion object {
        fun decodeEntities(s: String): String {
            if ('&' !in s) return s
            val out = StringBuilder(s.length)
            var i = 0
            while (i < s.length) {
                val c = s[i]
                val semi = if (c == '&') s.indexOf(';', i + 1) else -1
                if (semi < 0 || semi - i > 10) {
                    out.append(c)
                    i++
                    continue
                }
                val ent = s.substring(i + 1, semi)
                val rep: String? = when {
                    ent == "amp" -> "&"
                    ent == "lt" -> "<"
                    ent == "gt" -> ">"
                    ent == "quot" -> "\""
                    ent == "apos" -> "'"
                    ent.startsWith("#x") || ent.startsWith("#X") ->
                        ent.substring(2).toIntOrNull(16)?.let { String(Character.toChars(it)) }
                    ent.startsWith("#") -> ent.substring(1).toIntOrNull()?.let { String(Character.toChars(it)) }
                    else -> null
                }
                if (rep == null) {
                    out.append(c)
                    i++
                } else {
                    out.append(rep)
                    i = semi + 1
                }
            }
            return out.toString()
        }
    }
}
