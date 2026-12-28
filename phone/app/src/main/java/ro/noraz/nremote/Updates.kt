package ro.noraz.nremote

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * New versions, from noraz.ro: looked for at every opening, installed after a yes. Only
 * what carries our signature gets as far as Android's installer.
 */
object Updates {
    enum class At { Idle, Checking, Latest, Ready, Downloading, Installing, Failed }

    var at by mutableStateOf(At.Idle)
    var version by mutableStateOf("")
    var pct by mutableIntStateOf(0)
    /** The question is on screen. */
    var ask by mutableStateOf(false)
    private var text = ""
    private var size = 0L
    private var last = 0L
    private val one = Mutex()
    private val prefs get() = Model.app.getSharedPreferences("look", Context.MODE_PRIVATE)

    val busy get() = at == At.Downloading || at == At.Installing

    private suspend fun fetch(what: String): HttpURLConnection {
        val site = core("site") as JSONObject
        return withContext(Dispatchers.IO) {
            (URL(site.getString("url") + "?f=$what").openConnection() as HttpURLConnection).apply {
                connectTimeout = 15000
                readTimeout = 60000
                instanceFollowRedirects = false
                setRequestProperty("X-Nremote", site.getString("access"))
                setRequestProperty("User-Agent", "Nremote")
                if (responseCode != 200) throw Refused("HTTP $responseCode")
            }
        }
    }

    /** By itself every three hours at most, or when asked. */
    suspend fun check(asked: Boolean) {
        if (one.isLocked || busy) return
        one.withLock {
            val now = SystemClock.elapsedRealtime()
            if (asked || last == 0L || now - last > 3 * 3600_000L) try {
                if (!(core("site") as JSONObject).getBoolean("updates")) return
                at = At.Checking
                val h = fetch("phone")
                text = withContext(Dispatchers.IO) { h.inputStream.use { i ->
                    val b = ByteArray(64 * 1024)
                    var n = 0
                    while (n < b.size) { val r = i.read(b, n, b.size - n); if (r < 0) break; n += r }
                    String(b, 0, n)
                } }
                val r = core("newer", "text" to text) as JSONObject
                version = r.getString("version")
                size = r.getLong("size")
                at = if (r.getBoolean("newer")) At.Ready else At.Latest
                last = now
            } catch (e: Exception) {
                Log.i("Nremote", "update: $e")
                at = if (asked) At.Failed else At.Idle
            }
            if (at == At.Ready && (asked || System.currentTimeMillis() > prefs.getLong("later", 0))) ask = true
        }
    }

    fun later() {
        ask = false
        if (at == At.Failed) at = At.Ready
        prefs.edit().putLong("later", System.currentTimeMillis() + 24 * 3600_000L).apply()
    }

    suspend fun install(c: Context) {
        if (busy) return
        if (!c.packageManager.canRequestPackageInstalls()) {
            c.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${c.packageName}")))
            return
        }
        ask = true
        try {
            at = At.Downloading
            pct = 0
            val f = File(c.cacheDir, "Nremote.apk")
            val h = fetch("apk")
            withContext(Dispatchers.IO) {
                h.inputStream.use { i -> f.outputStream().use { o ->
                    val b = ByteArray(64 * 1024)
                    var n = 0L
                    while (true) {
                        val r = i.read(b)
                        if (r < 0) break
                        n += r
                        if (n > size) throw Refused("too long")
                        o.write(b, 0, r)
                        pct = (n * 100 / size).toInt()
                    }
                } }
            }
            if (core("check", "text" to text, "file" to f.path) != true) throw Refused("signature")
            at = At.Installing
            withContext(Dispatchers.IO) {
                val pi = c.packageManager.packageInstaller
                pi.mySessions.forEach { try { pi.abandonSession(it.sessionId) } catch (_: Exception) {} }
                val p = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                p.setAppPackageName(c.packageName)
                // The user has just said yes; Android asks once more only the first time.
                if (Build.VERSION.SDK_INT >= 31) p.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                val id = pi.createSession(p)
                pi.openSession(id).use { s ->
                    s.openWrite("Nremote", 0, f.length()).use { o -> f.inputStream().use { it.copyTo(o) }; s.fsync(o) }
                    val back = PendingIntent.getBroadcast(c, id, Intent(c, Installed::class.java), PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0))
                    s.commit(back.intentSender)
                }
                f.delete()
            }
        } catch (e: Exception) {
            Log.i("Nremote", "install: $e")
            at = At.Failed
        }
    }
}

/** What Android's installer answers. */
class Installed : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                Updates.at = Updates.At.Ready
                Updates.ask = false
                @Suppress("DEPRECATION")
                val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                c.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            PackageInstaller.STATUS_SUCCESS -> { Updates.at = Updates.At.Latest; Updates.ask = false }
            PackageInstaller.STATUS_FAILURE_ABORTED -> { Updates.at = Updates.At.Ready; Updates.ask = false }
            else -> Updates.at = Updates.At.Failed
        }
    }
}
