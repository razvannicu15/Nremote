package ro.noraz.nremote

import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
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
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * New versions, from noraz.ro. Only what carries our signature gets as far as Android's
 * installer. Looked for at every opening and twice a day; downloaded at once and installed
 * when the app isn't in use.
 */
object Updates {
    enum class At { Idle, Checking, Latest, Downloading, Ready, Installing, Failed }

    var at by mutableStateOf(At.Idle)
    var version by mutableStateOf("")
    var pct by mutableIntStateOf(0)
    /** Android still wants a yes from the user: until Nremote has installed itself once. */
    var asks by mutableStateOf(true)
    private var last = 0L
    private val one = Mutex()

    private fun file(c: Context) = File(c.cacheDir, "Nremote.apk")

    fun alone(c: Context) = Build.VERSION.SDK_INT >= 31 && c.packageManager.canRequestPackageInstalls() &&
        c.packageManager.getInstallSourceInfo(c.packageName).installingPackageName == c.packageName

    private suspend fun ask(what: String): HttpURLConnection {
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
        if (one.isLocked) return
        one.withLock {
            val c = Model.app
            val now = SystemClock.elapsedRealtime()
            asks = !alone(c)
            if (at == At.Installing || !asked && last != 0L && now - last < 3 * 3600_000L && at != At.Failed) return
            try {
                if (!(core("site") as JSONObject).getBoolean("updates")) return
                if (at != At.Ready) at = At.Checking
                val h = ask("phone")
                val text = withContext(Dispatchers.IO) { h.inputStream.use { it.readNBytes(64 * 1024).decodeToString() } }
                val r = core("newer", "text" to text) as JSONObject
                last = now
                if (!r.getBoolean("newer")) {
                    at = At.Latest
                    file(c).delete()
                    return
                }
                version = r.getString("version")
                if (core("check", "text" to text, "file" to file(c).path) != true) fetch(c, r.getLong("size"))
                if (core("check", "text" to text, "file" to file(c).path) != true) throw Refused("signature")
                at = At.Ready
            } catch (e: Exception) {
                Log.i("Nremote", "update: $e")
                at = if (asked) At.Failed else At.Idle
            }
        }
    }

    private suspend fun fetch(c: Context, size: Long) {
        at = At.Downloading
        pct = 0
        val h = ask("apk")
        withContext(Dispatchers.IO) {
            h.inputStream.use { i -> file(c).outputStream().use { o ->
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
    }

    /** Nobody is looking and nothing is being copied: the moment to change versions. */
    suspend fun quietly(c: Context) {
        if (at == At.Ready && alone(c) && !Model.visible && Model.job == null && Model.code == null) install(c)
    }

    suspend fun install(c: Context) {
        if (!c.packageManager.canRequestPackageInstalls()) {
            c.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${c.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        val f = file(c)
        if (at != At.Ready || !f.exists()) return
        at = At.Installing
        try {
            withContext(Dispatchers.IO) {
                val pi = c.packageManager.packageInstaller
                pi.mySessions.forEach { try { pi.abandonSession(it.sessionId) } catch (_: Exception) {} }
                val p = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
                p.setAppPackageName(c.packageName)
                if (Build.VERSION.SDK_INT >= 31) p.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
                val id = pi.createSession(p)
                pi.openSession(id).use { s ->
                    s.openWrite("Nremote", 0, f.length()).use { o -> f.inputStream().use { it.copyTo(o) }; s.fsync(o) }
                    val back = PendingIntent.getBroadcast(c, id, Intent(c, Installed::class.java), PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0))
                    s.commit(back.intentSender)
                }
            }
        } catch (e: Exception) {
            Log.i("Nremote", "install: $e")
            at = At.Failed
        }
    }

    /** Twice a day on Wi-Fi, even if the app isn't opened. */
    fun plan(c: Context) {
        val s = c.getSystemService(JobScheduler::class.java)
        if (s.getPendingJob(1) != null) return
        s.schedule(JobInfo.Builder(1, ComponentName(c, Nightly::class.java)).setPeriodic(12 * 3600_000L).setRequiredNetworkType(JobInfo.NETWORK_TYPE_UNMETERED).setPersisted(true).build())
    }
}

class Nightly : JobService() {
    private var work: Job? = null

    override fun onStartJob(p: JobParameters): Boolean {
        work = Model.scope.launch {
            Updates.check(false)
            Updates.quietly(applicationContext)
            jobFinished(p, false)
        }
        return true
    }

    override fun onStopJob(p: JobParameters): Boolean {
        work?.cancel()
        return true
    }
}

/** What Android's installer answers. */
class Installed : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                Updates.asks = true
                Updates.at = Updates.At.Ready
                // From the background it would only be a surprise; the list shows it next time.
                if (!Model.visible) return
                @Suppress("DEPRECATION")
                val ask = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                c.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            PackageInstaller.STATUS_SUCCESS -> Updates.at = Updates.At.Latest
            PackageInstaller.STATUS_FAILURE_ABORTED -> Updates.at = Updates.At.Ready
            else -> Updates.at = Updates.At.Failed
        }
    }
}
