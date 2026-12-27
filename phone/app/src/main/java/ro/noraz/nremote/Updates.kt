package ro.noraz.nremote

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** New versions, from noraz.ro. Only what carries our signature gets as far as Android's installer. */
object Updates {
    enum class At { Idle, Checking, Latest, Ready, Downloading, Installing, Failed }

    var at by mutableStateOf(At.Idle)
    var version by mutableStateOf("")
    var pct by mutableIntStateOf(0)
    private var text = ""
    private var last = 0L

    private suspend fun ask(what: String): HttpURLConnection {
        val access = (core("site") as JSONObject).getString("access")
        return withContext(Dispatchers.IO) {
            (URL("https://noraz.ro/nremote/get.php?f=$what").openConnection() as HttpURLConnection).apply {
                connectTimeout = 15000
                readTimeout = 60000
                instanceFollowRedirects = false
                setRequestProperty("X-Nremote", access)
                setRequestProperty("User-Agent", "Nremote")
                if (responseCode != 200) throw Refused("HTTP $responseCode")
            }
        }
    }

    /** By itself every three hours at most, or when asked. */
    suspend fun check(asked: Boolean) {
        if (at == At.Checking || at == At.Downloading || at == At.Installing) return
        val now = android.os.SystemClock.elapsedRealtime()
        if (!asked && (last != 0L && now - last < 3 * 3600_000L || at == At.Ready)) return
        try {
            if (!(core("site") as JSONObject).getBoolean("updates")) return
            at = At.Checking
            val c = ask("phone")
            text = withContext(Dispatchers.IO) { c.inputStream.use { it.readNBytes(64 * 1024).decodeToString() } }
            val r = core("newer", "text" to text) as JSONObject
            version = r.getString("version")
            at = if (r.getBoolean("newer")) At.Ready else At.Latest
            last = now
        } catch (e: Exception) {
            at = if (asked) At.Failed else At.Idle
        }
    }

    suspend fun install(c: Context) {
        if (!c.packageManager.canRequestPackageInstalls()) {
            c.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${c.packageName}")))
            return
        }
        try {
            at = At.Downloading
            pct = 0
            val size = JSONObject(text).getLong("size")
            val f = File(c.cacheDir, "Nremote.apk")
            val h = ask("apk")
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
                val p = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                p.setAppPackageName(c.packageName)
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
            at = At.Failed
        }
    }
}

/** What Android's installer answers. */
class Installed : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                c.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                Updates.at = Updates.At.Ready
            }
            PackageInstaller.STATUS_SUCCESS -> Updates.at = Updates.At.Latest
            PackageInstaller.STATUS_FAILURE_ABORTED -> Updates.at = Updates.At.Ready
            else -> Updates.at = Updates.At.Failed
        }
    }
}
