package ro.noraz.nremote

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.MediaScannerConnection
import android.net.wifi.WifiManager
import android.os.PowerManager
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Keeps a copy going with the screen off or another app in front. */
class Transfer : Service() {
    private var loop: Job? = null
    private var awake: PowerManager.WakeLock? = null
    private var wifi: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startForeground(1, note(0, ""), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        if (loop == null) {
            awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Nremote:copy").apply { acquire(6 * 3600_000L) }
            @Suppress("DEPRECATION")
            wifi = getSystemService(WifiManager::class.java)?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "Nremote:copy")?.apply { acquire() }
            loop = Model.scope.launch { watch() }
        }
        return START_NOT_STICKY
    }

    private suspend fun watch() {
        while (true) {
            val j = try { core("job") as JSONObject } catch (_: Exception) { JSONObject().put("state", "none") }
            val state = j.getString("state")
            if (state != "running") {
                Model.copied(state, j)
                val a = j.optJSONArray("arrived")
                val files = (0 until (a?.length() ?: 0)).map { a!!.getString(it) }.filter { it.startsWith("/") }
                // So that new pictures show up in the gallery.
                if (files.isNotEmpty()) MediaScannerConnection.scanFile(applicationContext, files.toTypedArray(), null, null)
                break
            }
            val total = j.getLong("total")
            val pct = if (total > 0) (j.getLong("done") * 100 / total).toInt().coerceIn(0, 100) else 0
            val file = j.getString("file").substringAfterLast('/').substringAfterLast('\\')
            Model.job = Model.Copying(file, pct)
            getSystemService(NotificationManager::class.java).notify(1, note(pct, file))
            delay(500)
        }
        stopSelf()
    }

    private fun note(pct: Int, file: String): Notification {
        val m = getSystemService(NotificationManager::class.java)
        m.createNotificationChannel(NotificationChannel("copy", t("Transferuri", "Transfers"), NotificationManager.IMPORTANCE_LOW))
        return Notification.Builder(this, "copy")
            .setSmallIcon(R.drawable.note)
            .setContentTitle(t("Se copiază", "Copying") + "  $pct%")
            .setContentText(file)
            .setProgress(100, pct, false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
            .build()
    }

    /** Android lets such work run for some hours a day at most. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Model.stopCopy()
        stopSelf()
    }

    override fun onDestroy() {
        loop?.cancel()
        awake?.let { if (it.isHeld) it.release() }
        wifi?.let { if (it.isHeld) it.release() }
        Model.maybeLock()
        Model.scope.launch { Updates.quietly(applicationContext) }
        super.onDestroy()
    }

    companion object {
        fun begin(c: Context) = c.startForegroundService(Intent(c, Transfer::class.java))
    }
}
