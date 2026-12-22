package dev.livtvee.tv.core

import java.io.File
import java.util.UUID

/**
 * Reads and writes the app's JSON files in its private data folder (`store.rs`). Writes go
 * through a temporary file, so a crash never leaves half a file.
 */
class Store(val dir: File) {
    val cacheDir: File get() = File(dir, "cache").apply { mkdirs() }

    fun loadSettings(): AppSettings {
        val f = File(dir, "settings.json")
        if (!f.exists()) return AppSettings()
        return try {
            AppJson.decodeFromString(AppSettings.serializer(), f.readText())
        } catch (e: Exception) {
            // Keep the unreadable file for inspection and start from defaults.
            f.renameTo(File(dir, "settings.corrupt-${System.currentTimeMillis()}.json"))
            AppSettings()
        }
    }

    fun saveSettings(settings: AppSettings) =
        writeAtomic(File(dir, "settings.json"), AppJson.encodeToString(AppSettings.serializer(), settings))

    /** A stable 16-hex-digit device id, created once. */
    fun deviceId(): String {
        val f = File(dir, "device_id.txt")
        f.takeIf { it.exists() }?.readText()?.trim()?.takeIf { it.length == 16 }?.let { return it }
        val id = UUID.randomUUID().toString().replace("-", "").take(16)
        writeAtomic(f, id)
        return id
    }

    private fun writeAtomic(target: File, text: String) {
        dir.mkdirs()
        val tmp = File(target.path + ".tmp")
        tmp.writeText(text)
        if (!tmp.renameTo(target)) {
            target.delete()
            tmp.renameTo(target)
        }
    }
}
