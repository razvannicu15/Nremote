package ro.noraz.nremote

import android.Manifest
import android.app.KeyguardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.security.keystore.UserNotAuthenticatedException
import android.util.Log
import android.provider.Settings
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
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
    private var leftover = false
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
            val stay = code || Model.phase == Model.Phase.Open && Model.screen == Model.Screen.Desk
            LaunchedEffect(stay) {
                // The code only works while the app is open; a desktop is looked at without being touched.
                if (stay) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            }
            App(dark, this)
        }
    }

    override fun onStart() {
        super.onStart()
        // Android 10 asks for the PIN on a screen of its own; back from it isn't a new opening.
        fresh = !asking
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
        if (has && leftover) {
            // The keyboard of Android 10's PIN screen would stay over ours.
            leftover = false
            val hide = { getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(window.decorView.windowToken, 0); Unit }
            hide()
            window.decorView.postDelayed(hide, 400)
        }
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
        val open = { c: Cipher -> Model.open(vault.open(c)) }
        try {
            Model.phase = Model.Phase.Locked
            if (vault.guarded) approve(vault::door, open) else open(vault.door())
        } catch (e: Exception) {
            // Without a lock on the phone the chip refuses to keep such a key.
            Log.i("Nremote", "key: $e")
            Model.phase = if (secure()) {
                Model.trouble = e.toString()
                Model.Phase.Failed
            } else Model.Phase.NoLock
        }
    }

    private fun secure() = getSystemService(KeyguardManager::class.java).isDeviceSecure

    fun startOver() {
        vault.forget()
        Model.guarded = true
        Model.phase = Model.Phase.Locked
        unlock()
    }

    private var approved: (() -> Unit)? = null
    private val old = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        asking = false
        leftover = true
        val f = approved
        approved = null
        if (r.resultCode == RESULT_OK) f?.invoke()
    }

    private fun finish(f: () -> Unit) {
        try { f() } catch (e: Exception) {
            Log.i("Nremote", "key: $e")
            Model.trouble = e.toString()
            Model.phase = Model.Phase.Failed
        }
    }

    /** The fingerprint or the phone's PIN, then the cipher it opens. */
    private fun approve(door: () -> Cipher, then: (Cipher) -> Unit) {
        if (Build.VERSION.SDK_INT < 30) {
            try { door() } catch (_: UserNotAuthenticatedException) {}
            @Suppress("DEPRECATION")
            val i = getSystemService(KeyguardManager::class.java).createConfirmDeviceCredentialIntent("Nremote", null) ?: throw IllegalStateException("no lock")
            asking = true
            Model.trouble = ""
            approved = { finish { then(door()) } }
            return old.launch(i)
        }
        val cipher = door()
        asking = true
        Model.trouble = ""
        BiometricPrompt.Builder(this)
            .setTitle("Nremote")
            .setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL)
            .setConfirmationRequired(false)
            .build()
            .authenticate(BiometricPrompt.CryptoObject(cipher), CancellationSignal(), mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(r: BiometricPrompt.AuthenticationResult) {
                    asking = false
                    val c = r.cryptoObject?.cipher ?: return
                    finish { then(c) }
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
            if (on) approve({ vault.sealer(true) }) { done(it) } else approve(vault::door) { done(vault.sealer(false)) }
        } catch (e: Exception) {
            Model.say(t("Pune întâi un blocaj de ecran în setările telefonului.", "Set a screen lock in the phone's settings first."))
        }
    }

    private val files = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { r ->
        if (r.values.all { it }) Model.reload()
        // Refused for good: only the settings help now.
        else if (!shouldShowRequestPermissionRationale(Manifest.permission.WRITE_EXTERNAL_STORAGE)) startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
    }

    /** On Android 10; later ones have a page of settings for it. */
    fun mayFiles() = files.launch(arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE))

    fun mayNotify() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
