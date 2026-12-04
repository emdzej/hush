package app.hush

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import uniffi.hush_ffi.HushException
import uniffi.hush_ffi.KeyWrapper
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Wraps the engine's small secrets (device key, database key, vault key) under an AES-256-GCM key
 * that lives in the Android Keystore and cannot be exported. Hardware-backed (TEE/StrongBox) where the
 * device provides it. The wrapped blob is `iv(12) || ciphertext+tag`; the secret's name is bound in as
 * associated data so a blob cannot be moved to another name.
 *
 * The key needs no user authentication: Autofill and the keyboard must work with the screen locked
 * or unlocked per their own gates. The vault is gated in the app's UI, not by this key.
 */
class AndroidKeyWrapper(private val alias: String = "app.hush.wrap.v1") : KeyWrapper {
    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(alias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run { init(spec); generateKey() }
    }

    override fun wrap(name: String, plain: ByteArray): ByteArray = try {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        c.updateAAD(name.toByteArray())
        c.iv + c.doFinal(plain)
    } catch (e: Exception) {
        throw HushException.Failed("key wrap failed: ${e.javaClass.simpleName}")
    }

    override fun unwrap(name: String, wrapped: ByteArray): ByteArray = try {
        require(wrapped.size > 12 + 16) { "short blob" }
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, wrapped, 0, 12))
        c.updateAAD(name.toByteArray())
        c.doFinal(wrapped, 12, wrapped.size - 12)
    } catch (e: Exception) {
        throw HushException.Failed("key unwrap failed: ${e.javaClass.simpleName}")
    }
}
