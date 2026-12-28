package ro.noraz.nremote

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * This phone's identity among the PCs. It lies on the phone only sealed with a key
 * that the security chip gives out for one use, after the fingerprint or the PIN.
 */
class Vault(private val app: Context) {
    private val prefs = app.getSharedPreferences("vault", Context.MODE_PRIVATE)
    private val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    /** Asks for the fingerprint (or the phone's PIN) when opening. */
    val guarded get() = prefs.getBoolean("guarded", true)
    private val sealed get() = prefs.getString("sealed", null)

    private fun chipKey(guarded: Boolean): SecretKey {
        val name = if (guarded) "guarded" else "plain"
        (store.getKey(name, null) as? SecretKey)?.let { return it }
        val s = KeyGenParameterSpec.Builder(name, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
        if (guarded) {
            s.setUserAuthenticationRequired(true)
            if (Build.VERSION.SDK_INT >= 30) s.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)
            // Android 10 can't tie one use to the PIN: the key works for some seconds after it.
            else @Suppress("DEPRECATION") s.setUserAuthenticationValidityDurationSeconds(15)
        }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run { init(s.build()); generateKey() }
    }

    private fun seal(guarded: Boolean) = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, chipKey(guarded)) }

    /** The cipher that opens the identity, or that seals a new one the first time. */
    fun door(): Cipher {
        val b = sealed?.let { Base64.decode(it, Base64.NO_WRAP) } ?: return seal(guarded)
        return try {
            Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, chipKey(guarded), GCMParameterSpec(128, b, 0, 12)) }
        } catch (e: KeyPermanentlyInvalidatedException) {
            // The phone's lock was taken off meanwhile: the old identity is gone for good.
            forget()
            seal(guarded)
        }
    }

    /** `door` has been approved: the identity, as text. */
    fun open(door: Cipher): String {
        val b = sealed?.let { Base64.decode(it, Base64.NO_WRAP) }
        if (b != null) return hex(door.doFinal(b, 12, b.size - 12))
        val fresh = ByteArray(32).also { SecureRandom().nextBytes(it) }
        keep(fresh, door, guarded)
        return hex(fresh)
    }

    /** For turning the fingerprint on or off: seals the same identity again. */
    fun sealer(guarded: Boolean) = seal(guarded)

    fun keep(key: ByteArray, door: Cipher, guarded: Boolean) {
        val out = door.iv + door.doFinal(key)
        prefs.edit().putString("sealed", Base64.encodeToString(out, Base64.NO_WRAP)).putBoolean("guarded", guarded).commit()
        store.deleteEntry(if (guarded) "plain" else "guarded")
    }

    fun forget() {
        prefs.edit().remove("sealed").putBoolean("guarded", true).commit()
        listOf("guarded", "plain").forEach { store.deleteEntry(it) }
        folder(app).deleteRecursively()
    }

    companion object {
        fun folder(c: Context) = File(c.noBackupFilesDir, "own")
        fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }
        fun bytes(s: String) = ByteArray(s.length / 2) { s.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
    }
}
