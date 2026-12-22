package dev.livtvee.tv.core

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.serialization.encodeToString
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * JioTV sign-in tokens, encrypted with an AES key that lives in the Android Keystore and never
 * leaves the device (the desktop keeps a plain `credentials.json`). The file is excluded from
 * backups by `data_extraction_rules.xml`.
 */
class CredentialStore(dir: File) {
    private val file = File(dir, "jio.bin")

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    /** The saved tokens, or empty ones when there are none or they can't be read. */
    fun load(): JioCredentials = runCatching {
        if (!file.exists()) return JioCredentials()
        val bytes = file.readBytes()
        val iv = bytes.copyOfRange(1, 1 + bytes[0])
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv))
        val json = cipher.doFinal(bytes, 1 + iv.size, bytes.size - 1 - iv.size).toString(Charsets.UTF_8)
        AppJson.decodeFromString<JioCredentials>(json)
    }.getOrDefault(JioCredentials())

    fun save(c: JioCredentials) {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val iv = cipher.iv
        val body = cipher.doFinal(AppJson.encodeToString(c).toByteArray(Charsets.UTF_8))
        val tmp = File(file.parentFile, "jio.bin.tmp")
        tmp.writeBytes(byteArrayOf(iv.size.toByte()) + iv + body)
        if (!tmp.renameTo(file)) {
            file.delete()
            tmp.renameTo(file)
        }
    }

    fun clear() {
        file.delete()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "livtvee-jio"
        const val TRANSFORM = "AES/GCM/NoPadding"
    }
}
