package ro.noraz.nremote

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Point
import android.graphics.Rect
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.util.Log
import android.view.KeyEvent
import android.view.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** The desktop of a PC, while it is open. The view draws it, the engine there does the work. */
object Desktop {
    enum class At { Opening, On, Again, Closed }
    /** Off, for the next key, until tapped again. */
    enum class Held { No, Once, Yes }

    class Shape(val image: Bitmap, val hot: Point)

    private val prefs by lazy { Model.app.getSharedPreferences("desk", Context.MODE_PRIVATE) }
    var pc by mutableStateOf<Pc?>(null)
        private set
    var at by mutableStateOf(At.Opening)
        private set
    var why by mutableStateOf("")
        private set
    var screens by mutableStateOf(listOf<Rect>())
        private set
    var shown by mutableStateOf(listOf<Int>())
        private set
    /** A pointer moved like on a touchpad, instead of clicking where it is touched. */
    var pad by mutableStateOf(false)
        private set
    var quality by mutableIntStateOf(3)
        private set
    var keys by mutableStateOf(false)
    var held by mutableStateOf(mapOf<Int, Held>())
        private set
    var help by mutableStateOf(false)
    var zoomed by mutableStateOf(false)
    var shape by mutableStateOf<Shape?>(null)
        private set
    /** On the PC's desktop, in its own points. */
    var pointer = Point()
    var view: DeskView? = null

    private val shapes = HashMap<String, Shape>()
    private val players = HashMap<Int, Player>()
    private val sender = Executors.newSingleThreadExecutor()
    private val line = sender.asCoroutineDispatcher()
    @Volatile private var turn = 0

    // ---- open and closed

    fun open(p: Pc) {
        close()
        pc = p
        at = At.Opening
        why = ""
        screens = emptyList()
        shown = emptyList()
        zoomed = false
        shape = null
        pad = prefs.getBoolean("pad", false)
        quality = prefs.getInt("quality", 3)
        help = !prefs.getBoolean("helped", false)
        clipAt = clips.primaryClipDescription?.timestamp ?: 0
        clips.addPrimaryClipChangedListener(listener)
        Model.screen = Model.Screen.Desk
        val me = ++turn
        Model.scope.launch {
            val a = withContext(line) { JSONObject(Core.call(JSONObject().put("op", "desk").put("id", p.id).put("quality", quality).toString())) }
            if (a.has("err")) return@launch end(a.getString("err"))
            if (me == turn) thread(name = "desk") { listen(me) }
        }
    }

    fun close() {
        if (pc == null) return
        letGo()
        turn++
        clips.removePrimaryClipChangedListener(listener)
        pc = null
        keys = false
        shapes.clear()
        sender.execute { Core.call("""{"op":"enddesk"}""") }
        if (Model.screen == Model.Screen.Desk) Model.screen = Model.Screen.List
    }

    private fun end(e: String) {
        why = e
        at = At.Closed
        keys = false
    }

    private fun listen(me: Int) {
        while (me == turn) {
            val b = Core.next() ?: continue
            if (me != turn) return
            when (b[0].toInt().toChar()) {
                'V' -> synchronized(players) { players[b[1].toInt()] }?.give(b)
                'C' -> shaped(ByteBuffer.wrap(b, 1, b.size - 1))
                else -> JSONObject(String(b, 1, b.size - 1)).let { j -> Model.scope.launch(Dispatchers.Main) { if (me == turn) heard(j) } }
            }
        }
    }

    private fun heard(j: JSONObject) {
        when (j.optString("state")) {
            "on" -> { at = At.On; held = emptyMap() }
            "again" -> at = At.Again
            "opening" -> at = At.Opening
            "closed" -> end(j.optString("why"))
        }
        j.optJSONArray("displays")?.let { a ->
            screens = (0 until a.length()).map { i -> a.getJSONArray(i).run { Rect(getInt(0), getInt(1), getInt(0) + getInt(2), getInt(1) + getInt(3)) } }
            shown = j.getJSONArray("shown").let { s -> (0 until s.length()).map { s.getInt(it) }.filter { it < screens.size } }
            view?.arrange()
        }
        j.optJSONArray("at")?.let { view?.pointed(it.getInt(0), it.getInt(1)) }
        if (j.has("shape")) shapes[j.getString("shape")]?.let { shape = it; view?.invalidate() }
        if (j.has("clip")) {
            clips.setPrimaryClip(ClipData.newPlainText("Nremote", j.getString("clip")))
            clipAt = clips.primaryClipDescription?.timestamp ?: 0
        }
    }

    private fun shaped(b: ByteBuffer) {
        val id = java.lang.Long.toUnsignedString(b.long)
        val hot = Point(b.int, b.int)
        val image = Bitmap.createBitmap(b.int, b.int, Bitmap.Config.ARGB_8888)
        val n = image.width * image.height
        // As the engine gives them: red, green, blue, how solid.
        image.setPixels(IntArray(n) { val r = b.get().toInt() and 255; val g = b.get().toInt() and 255; val u = b.get().toInt() and 255; (b.get().toInt() shl 24) or (r shl 16) or (g shl 8) or u }, 0, image.width, 0, 0, image.width, image.height)
        val s = Shape(image, hot)
        Model.scope.launch(Dispatchers.Main) { shapes[id] = s; shape = s; view?.invalidate() }
    }

    // ---- what is done here goes there, in the same order

    private fun act(what: String, vararg v: Pair<String, Any>) { if (at == At.On) put(what, *v) }

    private fun put(what: String, vararg v: Pair<String, Any>) {
        val a = JSONObject().put("do", what)
        v.forEach { (k, x) -> a.put(k, x) }
        val q = JSONObject().put("op", "act").put("act", a).toString()
        sender.execute { Core.call(q) }
    }

    fun move(x: Int, y: Int) { pointer.set(x, y); act("mouse", "mask" to 0, "x" to x, "y" to y) }
    /** 1 left, 2 right, 4 the wheel. */
    fun button(b: Int, down: Boolean) {
        act("mouse", "mask" to ((b shl 3) or if (down) 1 else 2), "x" to pointer.x, "y" to pointer.y)
        if (!down) once()
    }
    fun click(b: Int) { button(b, true); button(b, false) }
    fun wheel(x: Int, y: Int) = act("mouse", "mask" to 3, "x" to x, "y" to y)

    fun key(code: Int, down: Boolean, e: KeyEvent? = null) = act("key", "code" to code, "down" to down, "caps" to (e?.isCapsLockOn ?: false), "num" to (e?.isNumLockOn ?: true))
    fun press(code: Int) { key(code, true); key(code, false); once() }
    fun chord(vararg codes: Int) { codes.forEach { key(it, true) }; codes.reversed().forEach { key(it, false) } }

    fun type(s: String) {
        for (part in s.split(Regex("(?<=\n)|(?=\n)"))) when {
            part.isEmpty() -> {}
            part == "\n" -> press(28)
            // With Ctrl or Alt held it's a key, not a letter.
            held.isNotEmpty() -> part.forEach { c -> Keys.of(c)?.let { press(it) } ?: act("text", "text" to c.toString()) }
            else -> act("text", "text" to part)
        }
    }

    fun hold(code: Int) {
        val now = held[code] ?: Held.No
        held = when (now) {
            Held.No -> { key(code, true); held + (code to Held.Once) }
            Held.Once -> held + (code to Held.Yes)
            Held.Yes -> { key(code, false); held - code }
        }
    }

    private fun once() {
        val o = held.filter { it.value == Held.Once }.keys
        if (o.isEmpty()) return
        o.forEach { key(it, false) }
        held = held - o
    }

    fun letGo() { held.keys.forEach { key(it, false) }; held = emptyMap() }

    fun show(set: List<Int>) = act("show", "set" to JSONArray(set))
    fun refresh(display: Int) = put("refresh", "display" to display)
    fun ctrlAltDel() = act("sas")
    fun lockPc() = act("lock")
    fun restart() = act("restart")
    fun pickQuality(q: Int) { quality = q; prefs.edit().putInt("quality", q).apply(); act("quality", "q" to q) }
    fun pickPad(on: Boolean) { pad = on; prefs.edit().putBoolean("pad", on).apply(); view?.invalidate() }
    fun helped() { help = false; prefs.edit().putBoolean("helped", true).apply() }

    // ---- copied text

    private val clips by lazy { Model.app.getSystemService(ClipboardManager::class.java) }
    private var clipAt = 0L
    private val listener = ClipboardManager.OnPrimaryClipChangedListener { copied() }

    /** Text copied on this device since then goes to the PC; what was there before stays here. */
    fun copied() {
        if (at != At.On) return
        // Null while another app is in front.
        val d = clips.primaryClipDescription ?: return
        if (d.timestamp == clipAt || !(d.hasMimeType("text/*"))) return
        clipAt = d.timestamp
        val s = clips.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() ?: return
        if (s.isNotEmpty() && s.length < 1_000_000) act("clip", "text" to s)
    }

    // ---- pictures

    fun surface(display: Int, s: Surface?, w: Int, h: Int) {
        synchronized(players) { players.remove(display) }?.stop()
        if (s == null) return
        synchronized(players) { players[display] = Player(display, s, w, h) }
        refresh(display)
    }
}

/** Unpacks the pictures of one screen onto its surface. */
class Player(private val display: Int, private val surface: Surface, private val w: Int, private val h: Int) {
    private val queue = LinkedBlockingQueue<ByteArray>()
    @Volatile private var over = false
    private val worker = thread(name = "screen $display") { work() }

    fun give(b: ByteArray) {
        // Too far behind: from a whole picture on.
        if (queue.size > 90) {
            queue.clear()
            behind = true
        }
        queue.add(b)
    }

    @Volatile private var behind = false

    fun stop() {
        over = true
        worker.interrupt()
        try { worker.join(1500) } catch (_: InterruptedException) {}
    }

    private fun make(): MediaCodec {
        val mime = MediaFormat.MIMETYPE_VIDEO_VP9
        // A chip that keeps the last picture to itself is no good for a desktop.
        val all = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder && mime in it.supportedTypes }
            .filter { it.getCapabilitiesForType(mime).videoCapabilities?.isSizeSupported(w, h) ?: false }
        val quick = all.firstOrNull { it.isHardwareAccelerated && it.getCapabilitiesForType(mime).isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency) }
        val soft = all.firstOrNull { it.isSoftwareOnly }.takeIf { w.toLong() * h <= 2600L * 1500 }
        val c = (quick ?: soft)?.let { MediaCodec.createByCodecName(it.name) } ?: MediaCodec.createDecoderByType(mime)
        Log.i("Nremote", "screen $display: $w x $h, ${c.name}")
        val f = MediaFormat.createVideoFormat(mime, w, h)
        f.setInteger(MediaFormat.KEY_PRIORITY, 0)
        if (quick != null) f.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, maxOf(1 shl 20, w * h))
        c.configure(f, surface, null, 0)
        c.start()
        return c
    }

    private fun work() {
        var codec: MediaCodec? = null
        var waiting = 0
        var last = 0L
        var asked = false
        val info = MediaCodec.BufferInfo()
        var n = 0L
        while (!over) try {
            val b = queue.poll(if (waiting > 0) 6 else 250, TimeUnit.MILLISECONDS)
            if (behind) { behind = false; codec?.release(); codec = null; Desktop.refresh(display) }
            if (b != null && (codec != null || b[2].toInt() == 1)) {
                val c = codec ?: make().also { codec = it; waiting = 0; Log.i("Nremote", "screen $display: first picture") }
                var i = -1
                val t = System.nanoTime()
                while (i < 0 && !over) {
                    i = c.dequeueInputBuffer(5000)
                    if (i < 0) waiting -= draw(c, info)
                    if (System.nanoTime() - t > 3_000_000_000) throw IllegalStateException("stuck")
                }
                if (over) break
                c.getInputBuffer(i)!!.apply { clear(); put(b, 3, b.size - 3) }
                c.queueInputBuffer(i, 0, b.size - 3, ++n * 1000, 0)
                waiting++
                last = System.nanoTime()
                asked = false
            }
            codec?.let { waiting = maxOf(0, waiting - draw(it, info)) }
            // It keeps one back all the same: the next one pushes it out.
            if (waiting > 0 && !asked && System.nanoTime() - last > 250_000_000) { asked = true; Desktop.refresh(display) }
            if (waiting > 0 && asked && System.nanoTime() - last > 1_000_000_000) waiting = 0
        } catch (_: InterruptedException) {
        } catch (e: Exception) {
            if (over) break
            Log.i("Nremote", "screen $display: $e")
            try { codec?.release() } catch (_: Exception) {}
            codec = null
            queue.clear()
            try { Thread.sleep(300) } catch (_: InterruptedException) {}
            Desktop.refresh(display)
        }
        try { codec?.release() } catch (_: Exception) {}
    }

    private fun draw(c: MediaCodec, info: MediaCodec.BufferInfo): Int {
        var k = 0
        while (true) {
            val i = c.dequeueOutputBuffer(info, 0)
            if (i >= 0) { c.releaseOutputBuffer(i, true); k++ } else if (i == MediaCodec.INFO_TRY_AGAIN_LATER) return k
        }
    }
}

/** Keys by their place on the keyboard: the same numbers on Linux, Android and, after the core, Windows. */
object Keys {
    const val CTRL = 29; const val SHIFT = 42; const val ALT = 56; const val WIN = 125
    private val rows = listOf(2 to "1234567890-=", 16 to "qwertyuiop[]", 30 to "asdfghjkl;'`", 43 to "\\zxcvbnm,./", 57 to " ")
    private val chars = HashMap<Char, Int>().apply { rows.forEach { (from, s) -> s.forEachIndexed { i, c -> put(c, from + i) } }; put('\n', 28); put('\t', 15) }
    fun of(c: Char): Int? = chars[c.lowercaseChar()]

    private val named = mapOf(
        KeyEvent.KEYCODE_ESCAPE to 1, KeyEvent.KEYCODE_DEL to 14, KeyEvent.KEYCODE_TAB to 15, KeyEvent.KEYCODE_ENTER to 28, KeyEvent.KEYCODE_NUMPAD_ENTER to 96,
        KeyEvent.KEYCODE_CTRL_LEFT to 29, KeyEvent.KEYCODE_CTRL_RIGHT to 97, KeyEvent.KEYCODE_SHIFT_LEFT to 42, KeyEvent.KEYCODE_SHIFT_RIGHT to 54,
        KeyEvent.KEYCODE_ALT_LEFT to 56, KeyEvent.KEYCODE_ALT_RIGHT to 100, KeyEvent.KEYCODE_META_LEFT to 125, KeyEvent.KEYCODE_META_RIGHT to 126,
        KeyEvent.KEYCODE_DPAD_UP to 103, KeyEvent.KEYCODE_DPAD_DOWN to 108, KeyEvent.KEYCODE_DPAD_LEFT to 105, KeyEvent.KEYCODE_DPAD_RIGHT to 106,
        KeyEvent.KEYCODE_MOVE_HOME to 102, KeyEvent.KEYCODE_MOVE_END to 107, KeyEvent.KEYCODE_PAGE_UP to 104, KeyEvent.KEYCODE_PAGE_DOWN to 109,
        KeyEvent.KEYCODE_INSERT to 110, KeyEvent.KEYCODE_FORWARD_DEL to 111,
    ) + (0..9).associate { KeyEvent.KEYCODE_F1 + it to 59 + it } + mapOf(KeyEvent.KEYCODE_F11 to 87, KeyEvent.KEYCODE_F12 to 88)

    /** A key of this device; null for those that stay here (volume, back). */
    fun of(e: KeyEvent): Int? = when {
        e.scanCode in 1..111 || e.scanCode in 125..127 -> e.scanCode
        e.scanCode != 0 -> null
        else -> named[e.keyCode]
    }
}
