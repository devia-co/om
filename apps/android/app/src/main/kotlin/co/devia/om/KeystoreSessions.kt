package co.devia.om

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import co.devia.om.core.SessionStore
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the session between launches, encrypted with a key that never
 * leaves the phone's Keystore. A session that cannot be read back, for
 * instance after the key was lost, counts as no session.
 */
class KeystoreSessions(context: Context) : SessionStore {
    private val kept = context.getSharedPreferences("session", Context.MODE_PRIVATE)

    override fun load(): String? {
        val written = kept.getString(TOKEN, null) ?: return null
        return try {
            val (start, sealed) = written.split(":").map { Base64.decode(it, Base64.NO_WRAP) }
            val cipher = Cipher.getInstance(FORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, start))
            String(cipher.doFinal(sealed), Charsets.UTF_8)
        } catch (_: Exception) {
            null
        }
    }

    override fun save(token: String) {
        val cipher = Cipher.getInstance(FORM)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val sealed = cipher.doFinal(token.toByteArray(Charsets.UTF_8))
        val written = listOf(cipher.iv, sealed).joinToString(":") { Base64.encodeToString(it, Base64.NO_WRAP) }
        kept.edit().putString(TOKEN, written).apply()
    }

    override fun clear() {
        kept.edit().remove(TOKEN).apply()
    }

    private fun key(): SecretKey {
        val keystore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keystore.getKey(KEY, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build(),
        )
        return generator.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val KEY = "om.session"
        const val TOKEN = "token"
        const val FORM = "AES/GCM/NoPadding"
    }
}
