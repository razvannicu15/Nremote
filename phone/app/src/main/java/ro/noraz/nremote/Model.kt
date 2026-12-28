package ro.noraz.nremote

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.os.Build
import android.os.Environment
import android.os.StatFs
import android.os.SystemClock
import android.os.storage.StorageManager
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.text.Collator

class Nremote : Application() {
    override fun onCreate() {
        super.onCreate()
        Model.begin(this)
    }
}

fun t(ro: String, en: String) = if (Model.en) en else ro

data class Pc(val id: String, val name: String, val status: String, val relay: Boolean, val phone: Boolean)

data class Item(val name: String, val dir: Boolean, val size: Long, val time: Long, /** Set for disks. */ val root: String? = null)

/** One of the two panels. An empty id is the phone. */
data class Pane(
    val id: String,
    val path: String = "",
    val items: List<Item> = emptyList(),
    val marks: Set<String> = emptySet(),
    val loading: Boolean = true,
    val error: String? = null,
)

object Model {
    enum class Phase { Locked, Opening, Open, NoLock, Failed }
    enum class Screen { List, Add, Settings, Files, Desk }
    data class Copying(val file: String, val pct: Int)
    data class Clash(val count: Int)

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    lateinit var app: Application
    private val prefs by lazy { app.getSharedPreferences("look", Context.MODE_PRIVATE) }

    var en by mutableStateOf(false)
    /** null: as the phone is set. */
    var dark by mutableStateOf<Boolean?>(null)

    var phase by mutableStateOf(Phase.Locked)
    var screen by mutableStateOf(Screen.List)
    var guarded by mutableStateOf(true)
    /** Only while unlocked. */
    var key: String? = null
        private set
    var trouble by mutableStateOf("")

    var loaded by mutableStateOf(false)
    var pcs by mutableStateOf(listOf<Pc>())
    var code by mutableStateOf<String?>(null)
    var codeLeft by mutableStateOf(0L)

    var panes by mutableStateOf(listOf(Pane("x"), Pane("")))
    var active by mutableIntStateOf(0)
    var job by mutableStateOf<Copying?>(null)
    var clash by mutableStateOf<Clash?>(null)
    /** A short word about what didn't work. */
    var note by mutableStateOf<String?>(null)

    private var visible = false
    private var leftAt = 0L
    private var ticker: Job? = null
    private var hush: Job? = null

    fun begin(a: Application) {
        app = a
        en = prefs.getString("lang", null)?.let { it == "en" } ?: (a.resources.configuration.locales[0].language != "ro")
        dark = prefs.getString("theme", null)?.let { it == "dark" }
        a.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            private var was = ""
            override fun onLinkPropertiesChanged(n: Network, p: LinkProperties) {
                val now = "$n ${p.linkAddresses}"
                if (now == was) return
                was = now
                scope.launch { if (phase == Phase.Open) try { core("network") } catch (_: Refused) {} }
            }
        })
    }

    fun language(e: Boolean) { en = e; prefs.edit().putString("lang", if (e) "en" else "ro").apply() }
    fun theme(d: Boolean) { dark = d; prefs.edit().putString("theme", if (d) "dark" else "light").apply() }

    // ---- open and locked

    fun open(k: String) {
        if (phase == Phase.Open || phase == Phase.Opening) return
        phase = Phase.Opening
        scope.launch {
            val name = Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
            val e = withContext(Dispatchers.IO) { Core.start(app, Vault.folder(app).path, k, name.take(40)) }
            if (e.isEmpty()) {
                key = k
                phase = Phase.Open
                tick()
                launch { Updates.check(false) }
            } else {
                trouble = e
                phase = Phase.Failed
            }
        }
    }

    private fun lock() {
        Desktop.close()
        ticker?.cancel()
        key = null
        phase = Phase.Locked
        loaded = false
        pcs = emptyList()
        code = null
        clash = null
        note = null
        panes = panes.map { it.copy(items = emptyList(), marks = emptySet(), loading = true, error = null) }
        scope.launch(Dispatchers.IO) { Core.stop() }
    }

    fun shown() {
        visible = true
        if (phase != Phase.Open) return
        if (job == null && SystemClock.elapsedRealtime() - leftAt > LEAVE) return lock()
        tick()
        if (screen == Screen.Files) reload()
        scope.launch {
            try { core("network") } catch (_: Refused) {}
            Updates.check(false)
        }
    }

    fun hidden() {
        visible = false
        leftAt = SystemClock.elapsedRealtime()
        ticker?.cancel()
        scope.launch { delay(LEAVE + 500); maybeLock() }
    }

    /** Not while something is being copied. */
    fun maybeLock() {
        if (!visible && phase == Phase.Open && job == null && SystemClock.elapsedRealtime() - leftAt > LEAVE) lock()
    }

    private fun tick() {
        ticker?.cancel()
        ticker = scope.launch {
            while (true) {
                try { look() } catch (_: Refused) {}
                delay(1000)
            }
        }
    }

    private suspend fun look() {
        val v = core("view") as JSONObject
        val was = pcs
        val a = v.getJSONArray("peers")
        pcs = (0 until a.length()).map { i -> a.getJSONObject(i).run { Pc(getString("id"), getString("name"), getString("status"), getBoolean("relay"), getBoolean("phone")) } }
        code = if (v.isNull("code")) null else v.getString("code")
        codeLeft = v.getLong("code_left")
        loaded = true
        if (pcs.isEmpty() && screen != Screen.Settings) { Desktop.close(); screen = Screen.List }
        if (Desktop.pc != null && pcs.none { it.id == Desktop.pc?.id }) Desktop.close()
        if (screen == Screen.Files) {
            val id = panes[0].id
            val now = pcs.find { it.id == id }
            if (now == null) screen = Screen.List
            // Back again: show its files without being asked.
            else if (now.status == "on" && was.find { it.id == id }?.status != "on" && panes[0].error != null) load(0)
        }
    }

    fun say(s: String) {
        note = s
        hush?.cancel()
        hush = scope.launch { delay(6000); note = null }
    }

    private fun run(f: suspend () -> Unit) = scope.launch { try { f() } catch (e: Refused) { say(plain(e.why)) } }

    fun wake(p: Pc) = run { core("wake", "id" to p.id); look() }
    fun remove(p: Pc) = run { core("remove", "id" to p.id); look() }
    fun rename(p: Pc, n: String) = run { core("rename", "id" to p.id, "name" to n); look() }

    /** What went wrong, in words. */
    fun plain(e: String): String {
        val l = e.lowercase()
        return when {
            l == "refused" -> t("Pe PC nu s-a dat permisiunea.", "Access wasn't allowed on the PC.")
            "no answer from the desktop" in l || l.startsWith("engine:") -> t("Desktopul de pe PC nu răspunde. Mai încearcă o dată.", "The PC's desktop doesn't answer. Try again.")
            "wake up" in l || "no answer" in l -> t("PC-ul nu răspunde.", "The PC doesn't answer.")
            "link lost" in l || "offline" in l -> t("Legătura s-a întrerupt.", "The connection was lost.")
            "exists" in l && "os error" !in l || "os error 183" in l || "os error 17" in l || "same name" in l -> t("Există deja ceva cu acest nume.", "Something with this name already exists.")
            "os error 32)" in l || "os error 33)" in l -> t("Fișierul e deschis într-un program pe PC.", "The file is open in a program on the PC.")
            "os error 112" in l || "os error 28)" in l || "os error 39)" in l -> t("Nu mai e loc pe disc.", "The disk is full.")
            "os error 5)" in l || "os error 13)" in l || "os error 1)" in l -> t("Acces refuzat.", "Access denied.")
            "os error 2)" in l || "os error 3)" in l -> t("Nu mai există.", "It no longer exists.")
            "os error 123" in l -> t("Numele nu e permis.", "This name isn't allowed.")
            else -> t("Nu a mers: ", "It didn't work: ") + e
        }
    }

    // ---- files

    /** The phone's own storage, and a card if there is one. */
    private fun volumes(): List<Pair<String, String>> {
        val own = Environment.getExternalStorageDirectory().path
        // Android 10 lets an app write only here, not on a card.
        if (Build.VERSION.SDK_INT < 30) return listOf(own to t("Memoria telefonului", "Phone storage"))
        return app.getSystemService(StorageManager::class.java).storageVolumes.mapNotNull { v ->
            val d = v.directory?.path ?: return@mapNotNull null
            d to if (d == own) t("Memoria telefonului", "Phone storage") else v.getDescription(app)
        }.sortedBy { it.first != own }
    }

    private fun top(id: String): String = if (id.isEmpty()) volumes().singleOrNull()?.first ?: "" else ""

    fun files(p: Pc) {
        if (job == null || panes[0].id != p.id) {
            // While copying, the panels stay with the copy's PC.
            if (job != null) return say(t("Așteaptă să se termine copierea.", "Wait for the copy to finish."))
            panes = listOf(Pane(p.id, prefs.getString("dir:${p.id}", null) ?: ""), Pane("", prefs.getString("dir:", null) ?: top("")))
            active = 0
        }
        screen = Screen.Files
        reload()
    }

    fun reload() { load(0); load(1) }

    private fun change(i: Int, f: (Pane) -> Pane) { panes = panes.mapIndexed { n, p -> if (n == i) f(p) else p } }

    fun allowed() = if (Build.VERSION.SDK_INT >= 30) Environment.isExternalStorageManager()
        else app.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED

    fun load(i: Int, path: String = panes[i].path) {
        val id = panes[i].id
        val moved = path != panes[i].path
        change(i) { it.copy(path = path, loading = true, error = null, items = if (moved) emptyList() else it.items, marks = if (moved) emptySet() else it.marks) }
        if (id.isEmpty() && !allowed()) return change(i) { it.copy(loading = false, items = emptyList()) }
        scope.launch {
            try {
                val got = listing(id, path)
                if (panes[i].id != id || panes[i].path != path) return@launch
                val names = got.map { it.name }.toSet()
                change(i) { it.copy(items = got, loading = false, marks = it.marks.intersect(names)) }
                prefs.edit().putString("dir:$id", path).apply()
            } catch (e: Refused) {
                if (panes[i].id != id || panes[i].path != path) return@launch
                // The folder from last time may be gone.
                val gone = "os error 2)" in e.why || "os error 3)" in e.why || "os error 21)" in e.why
                if (gone && path != top(id)) load(i, top(id)) else change(i) { it.copy(loading = false, items = emptyList(), marks = emptySet(), error = plain(e.why)) }
            }
        }
    }

    private suspend fun listing(id: String, path: String): List<Item> {
        if (path.isEmpty()) {
            if (id.isEmpty()) return volumes().map { (d, n) -> Item(n, true, StatFs(d).availableBytes, 0, d) }
            val a = core("drives", "id" to id) as JSONArray
            return (0 until a.length()).map { i -> a.getJSONObject(i).run { Item(getString("root").trimEnd('\\'), true, getLong("free"), 0, getString("root")) } }
        }
        val a = core("list", "id" to id, "path" to path) as JSONArray
        return withContext(Dispatchers.Default) {
            val c = Collator.getInstance()
            (0 until a.length()).map { i -> a.getJSONObject(i).run { Item(getString("n"), getBoolean("dir"), getLong("size"), getLong("time")) } }
                .filter { id.isNotEmpty() || !it.name.startsWith(".") }
                .filter { !it.name.endsWith(".nremote-part") }
                .sortedWith(compareBy<Item> { !it.dir }.thenComparing({ it.name }, c))
        }
    }

    private fun join(base: String, name: String): String {
        val s = if (base.startsWith("/")) "/" else "\\"
        return if (base.endsWith(s)) base + name else base + s + name
    }

    fun enter(i: Int, x: Item) { active = i; load(i, x.root ?: join(panes[i].path, x.name)) }

    /** The folder above; null at the top. */
    fun above(p: Pane): String? {
        if (p.path.isEmpty() || p.path == top(p.id)) return null
        if (p.id.isEmpty()) return if (volumes().any { it.first == p.path }) "" else File(p.path).parent
        val q = p.path.trimEnd('\\')
        val cut = q.lastIndexOf('\\')
        return if (cut < 0) "" else if (cut <= 2) q.substring(0, cut + 1) else q.substring(0, cut)
    }

    fun crumbs(p: Pane): String {
        if (p.path.isEmpty()) return ""
        if (p.id.isNotEmpty()) return p.path.trimEnd('\\').replace("\\", "  ›  ")
        val v = volumes()
        val own = v.firstOrNull { p.path.startsWith(it.first) } ?: return p.path
        val rest = p.path.removePrefix(own.first).trim('/').split('/').filter { it.isNotEmpty() }
        return ((if (v.size > 1) listOf(own.second) else emptyList()) + rest).joinToString("  ›  ")
    }

    fun mark(i: Int, x: Item) {
        active = i
        change(i) { it.copy(marks = if (x.name in it.marks) it.marks - x.name else it.marks + x.name) }
    }

    fun makeFolder(n: String) = change1 { p -> core("mkdir", "id" to p.id, "path" to join(p.path, n)) }

    fun renameFile(from: String, to: String) = change1 { p ->
        core("move", "id" to p.id, "from" to join(p.path, from), "to" to join(p.path, to))
    }

    fun delete(names: Set<String>) = change1 { p -> names.forEach { core("delete", "id" to p.id, "path" to join(p.path, it)) } }

    private fun change1(f: suspend (Pane) -> Unit): Job {
        val i = active
        return scope.launch {
            try {
                f(panes[i])
                change(i) { it.copy(marks = emptySet()) }
            } catch (e: Refused) {
                say(plain(e.why))
            }
            load(i)
        }
    }

    // ---- copying

    private var toPhone = false

    fun copy(moving: Boolean) {
        val (a, b) = panes[active] to panes[1 - active]
        if (job != null || a.marks.isEmpty() || b.path.isEmpty()) return
        job = Copying("", 0)
        toPhone = b.id.isEmpty()
        run {
            try {
                val r = core("plan", "from" to a.id, "src" to a.path, "names" to JSONArray(a.marks.toList()), "to" to b.id, "dst" to b.path, "moving" to moving) as JSONObject
                if (toPhone && r.getLong("total") > StatFs(b.path).availableBytes) {
                    job = null
                    say(t("Nu e loc destul pe telefon.", "Not enough room on the phone."))
                } else if (r.getInt("clashes") > 0) {
                    clash = Clash(r.getInt("clashes"))
                } else {
                    go(false)
                }
            } catch (e: Refused) {
                job = null
                throw e
            }
        }
    }

    fun answer(replace: Boolean?) {
        clash = null
        if (replace == null) job = null else run { go(replace) }
    }

    private suspend fun go(replace: Boolean) {
        core("go", "replace" to replace)
        Transfer.begin(app)
    }

    fun stopCopy() { run { core("stop") } }

    /** Called when the work ends, however it ends. */
    fun copied(state: String, j: JSONObject) {
        job = null
        if (state == "done") panes = panes.map { it.copy(marks = emptySet()) }
        if (state == "error") {
            val e = j.optString("error")
            say(plain(e))
        }
        if (phase == Phase.Open && screen == Screen.Files) reload()
    }

    private const val LEAVE = 60_000L
}
