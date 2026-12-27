package ro.noraz.nremote

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.util.Log
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import javax.crypto.Cipher

class MainActivity : ComponentActivity() {
    private lateinit var vault: Vault
    private var asking = false
    private var fresh = false
    private val notify = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        vault = Vault(applicationContext)
        Model.guarded = vault.guarded
        // The list of PCs isn't for the overview of recent apps.
        if (Build.VERSION.SDK_INT >= 33) setRecentsScreenshotEnabled(false)
        setContent {
            val dark = Model.dark ?: isSystemInDarkTheme()
            LaunchedEffect(dark) {
                val s = if (dark) SystemBarStyle.dark(Color.TRANSPARENT) else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                enableEdgeToEdge(s, s)
            }
            val code = Model.phase == Model.Phase.Open && Model.code != null
            LaunchedEffect(code) {
                // The code only works while the app is open.
                if (code) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
            App(dark, this)
        }
    }

    override fun onStart() {
        super.onStart()
        fresh = true
        Model.shown()
    }

    override fun onResume() {
        super.onResume()
        // Back from setting a lock on the phone.
        if (Model.phase == Model.Phase.NoLock) if (hasWindowFocus()) unlock() else fresh = true
    }

    /** Asks by itself once at each opening; earlier than this Android takes the question back. */
    override fun onWindowFocusChanged(has: Boolean) {
        super.onWindowFocusChanged(has)
        if (!has || !fresh) return
        fresh = false
        if (Model.phase == Model.Phase.Locked || Model.phase == Model.Phase.NoLock) unlock()
    }

    override fun onStop() {
        super.onStop()
        Model.hidden()
    }

    fun unlock() {
        if (asking) return
        val door = try { vault.door() } catch (e: Exception) {
            // Without a lock on the phone the chip refuses to keep such a key.
            Log.i("Nremote", "key: $e")
            Model.phase = if (getSystemService(android.app.KeyguardManager::class.java).isDeviceSecure) {
                Model.trouble = e.toString()
                Model.Phase.Failed
            } else Model.Phase.NoLock
            return
        }
        Model.phase = Model.Phase.Locked
        if (vault.guarded) approve(door) { Model.open(vault.open(it)) } else Model.open(vault.open(door))
    }

    fun startOver() {
        vault.forget()
        Model.guarded = true
        Model.phase = Model.Phase.Locked
        unlock()
    }

    private fun approve(door: Cipher, then: (Cipher) -> Unit) {
        asking = true
        Model.trouble = ""
        BiometricPrompt.Builder(this)
            .setTitle("Nremote")
            .setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL)
            .setConfirmationRequired(false)
            .build()
            .authenticate(BiometricPrompt.CryptoObject(door), CancellationSignal(), mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(r: BiometricPrompt.AuthenticationResult) {
                    asking = false
                    val c = r.cryptoObject?.cipher ?: return
                    try { then(c) } catch (e: Exception) {
                        Model.trouble = e.toString()
                        Model.phase = Model.Phase.Failed
                    }
                }

                override fun onAuthenticationError(code: Int, text: CharSequence) {
                    asking = false
                    Log.i("Nremote", "unlock: $code $text")
                    // 5 and 10: taken back, by Android or by the user.
                    Model.trouble = if (code == 5 || code == 10) "" else text.toString()
                }
            })
    }

    /** Asks for the fingerprint both ways. */
    fun guard(on: Boolean) {
        val k = Vault.bytes(Model.key ?: return)
        val done = { c: Cipher -> vault.keep(k, c, on); Model.guarded = on }
        try {
            if (on) approve(vault.sealer(true)) { done(it) } else approve(vault.door()) { done(vault.sealer(false)) }
        } catch (e: Exception) {
            Model.say(t("Pune întâi un blocaj de ecran în setările telefonului.", "Set a screen lock in the phone's settings first."))
        }
    }

    fun mayNotify() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
