package ro.noraz.nremote

import android.app.Activity
import android.view.inputmethod.InputMethodManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The PC's desktop on the whole screen, with a small bar like the one on the PCs. */
@Composable
fun DeskScreen(act: Activity) {
    var bar by remember { mutableStateOf(true) }
    var menu by remember { mutableStateOf(false) }
    var row by remember { mutableIntStateOf(0) }
    val ime = WindowInsets.ime.getBottom(LocalDensity.current)

    DisposableEffect(Unit) {
        val c = WindowCompat.getInsetsController(act.window, act.window.decorView)
        c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        c.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { c.hide(WindowInsetsCompat.Type.ime()); c.show(WindowInsetsCompat.Type.systemBars()) }
    }
    // Opens at the start, so it is seen once; then it stays out of the way.
    LaunchedEffect(Desktop.at, Desktop.help) { if (Desktop.at == Desktop.At.On && !Desktop.help) { delay(4000); if (!menu) bar = false } else bar = true }

    fun keyboard(on: Boolean) {
        Desktop.keys = on
        if (!on) Desktop.letGo()
        val v = Desktop.view ?: return
        v.requestFocus()
        act.getSystemService(InputMethodManager::class.java).restartInput(v)
        WindowCompat.getInsetsController(act.window, v).run { if (on) show(WindowInsetsCompat.Type.ime()) else hide(WindowInsetsCompat.Type.ime()) }
    }
    // Closed from the keyboard itself: our row goes with it.
    var up by remember { mutableStateOf(false) }
    LaunchedEffect(ime > 0) { if (ime > 0) up = true else if (up) { up = false; Desktop.keys = false; Desktop.letGo() } }

    BackHandler {
        when {
            Desktop.keys -> keyboard(false)
            Desktop.help -> Desktop.helped()
            !bar -> bar = true
            else -> Desktop.close()
        }
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        AndroidView({ DeskView(it) { if (!menu) bar = false } }, Modifier.fillMaxSize(), update = { it.cover(if (Desktop.keys) ime + row else 0) })
        when (Desktop.at) {
            Desktop.At.On -> {}
            Desktop.At.Closed -> Over {
                Text(Model.plain(Desktop.why), textAlign = TextAlign.Center)
                val again = { Desktop.pc?.let { Desktop.open(it) }; Unit }
                Press(t("Reîncearcă", "Try again"), main = true, onClick = again)
                if (Desktop.why == "refused") Desktop.pc?.let { PinWay(it.id, again) }
                Press(t("Înapoi", "Back")) { Desktop.close() }
            }
            else -> Over {
                var long by remember { mutableStateOf(false) }
                LaunchedEffect(Unit) { delay(4000); long = true }
                CircularProgressIndicator(Modifier.size(30.dp), color = l.ac, strokeWidth = 2.5.dp)
                Text(
                    when {
                        Desktop.at == Desktop.At.Again -> t("Se reia legătura...", "Reconnecting...")
                        // Someone at that PC may have to say yes first.
                        long -> t("Se așteaptă răspuns de la PC", "Waiting for an answer from the PC")
                        else -> t("Se conectează...", "Connecting...")
                    }, textAlign = TextAlign.Center,
                )
                // A right PIN ends the waiting there; the desktop then opens by itself.
                if (long) Desktop.pc?.let { PinWay(it.id) {} }
                Press(t("Renunță", "Cancel")) { Desktop.close() }
            }
        }
        if (Desktop.at == Desktop.At.On) Bar(bar, menu, { bar = it }, { menu = it }, { keyboard(!Desktop.keys) })
        if (Desktop.at == Desktop.At.On && Desktop.keys) {
            Box(Modifier.align(Alignment.BottomCenter).offset { IntOffset(0, -ime) }.onSizeChanged { row = it.height }) { KeyRow() }
        }
        if (Desktop.at == Desktop.At.On && Desktop.help) Help()
    }
}

@Composable
private fun Over(content: @Composable () -> Unit) = Box(Modifier.fillMaxSize().background(Color(0x99000000)), contentAlignment = Alignment.Center) {
    Card(Modifier.padding(24.dp).widthIn(min = 260.dp, max = 400.dp)) {
        Column(Modifier.padding(24.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) { content() }
    }
}

@Composable
private fun androidx.compose.foundation.layout.BoxScope.Bar(open: Boolean, menu: Boolean, set: (Boolean) -> Unit, setMenu: (Boolean) -> Unit, keyboard: () -> Unit) {
    var sure by remember { mutableStateOf(false) }
    val files = { Desktop.pc?.let { p -> Desktop.close(); Model.files(p) }; Unit }
    // On a narrow screen some of it moves into the menu.
    val signs = 6 + if (Desktop.screens.size > 1) Desktop.screens.size + 1 else 0
    val tight = LocalConfiguration.current.screenWidthDp < signs * 48 + 12
    Surface(
        Modifier.align(Alignment.TopCenter).windowInsetsPadding(WindowInsets.displayCutout).padding(top = if (open) 6.dp else 0.dp),
        shape = if (open) RoundedCornerShape(16.dp) else RoundedCornerShape(bottomStart = 14.dp, bottomEnd = 14.dp),
        color = if (open) l.sf else l.sf.copy(alpha = 0.72f), contentColor = l.tx, shadowElevation = if (open) 6.dp else 0.dp,
    ) {
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = if (open) 4.dp else 2.dp), verticalAlignment = Alignment.CenterVertically) {
            if (open) {
                val n = Desktop.screens.size
                if (n > 1) {
                    for (i in 0 until n) Pick("${i + 1}", null, t("Ecranul ${i + 1}", "Screen ${i + 1}"), Desktop.shown == listOf(i)) { Desktop.show(listOf(i)) }
                    Pick(null, Icons.screens, t("Toate ecranele", "All screens"), Desktop.shown.size == n) { Desktop.show((0 until n).toList()) }
                }
                Pick(null, Icons.mouse, "Mouse", Desktop.pad) { Desktop.pickPad(!Desktop.pad) }
                if (Desktop.zoomed && !tight) Pick(null, Icons.fit, t("Tot ecranul", "Whole screen"), false) { Desktop.view?.whole() }
            }
            Pick(null, Icons.keyboard, t("Tastatură", "Keyboard"), Desktop.keys, if (open) 48 else 40, keyboard)
            if (!open) Pick(null, Icons.dots, t("Bara", "Bar"), false, 40) { set(true) }
            if (open) {
                if (!tight) Pick(null, Icons.open, t("Fișiere", "Files"), false, act = files)
                Box {
                    Pick(null, Icons.dots, t("Meniu", "Menu"), menu) { setMenu(true) }
                    DropdownMenu(menu, { setMenu(false) }, containerColor = l.sf, shape = RoundedCornerShape(14.dp)) {
                        fun shut(f: () -> Unit) { setMenu(false); f() }
                        if (tight) {
                            Entry(t("Fișiere", "Files")) { shut(files) }
                            if (Desktop.zoomed) Entry(t("Tot ecranul", "Whole screen")) { shut { Desktop.view?.whole() } }
                            HorizontalDivider(color = l.ln)
                        }
                        Entry("Ctrl + Alt + Del") { shut(Desktop::ctrlAltDel) }
                        Entry(t("Blochează PC-ul", "Lock the PC")) { shut(Desktop::lockPc) }
                        Entry(t("Repornește PC-ul", "Restart the PC")) { shut { sure = true } }
                        HorizontalDivider(color = l.ln)
                        listOf(2 to t("Imagine rapidă", "Fast picture"), 3 to t("Imagine echilibrată", "Balanced picture"), 4 to t("Imagine clară", "Sharp picture")).forEach { (q, s) ->
                            Entry(s, Desktop.quality == q) { shut { Desktop.pickQuality(q) } }
                        }
                        HorizontalDivider(color = l.ln)
                        Entry(t("Cum se folosește", "How to use it")) { shut { Desktop.help = true } }
                    }
                }
                Pick(null, Icons.close, t("Închide", "Close"), false) { Desktop.close() }
            }
        }
    }
    if (sure) Sure(t("Repornești ${Desktop.pc?.name}?", "Restart ${Desktop.pc?.name}?"), t("Ce nu e salvat pe PC se pierde.", "Unsaved work on the PC is lost."), t("Repornește", "Restart"), { sure = false }) { Desktop.restart() }
}

@Composable
private fun Entry(label: String, on: Boolean = false, act: () -> Unit) = DropdownMenuItem(
    { Text(label, fontSize = 16.sp, color = l.tx) }, act,
    leadingIcon = { if (on) Sign(Icons.check, t("Ales", "Chosen"), l.ac) else Spacer(Modifier.size(24.dp)) },
)

@Composable
private fun Pick(word: String?, sign: ImageVector?, says: String, on: Boolean, size: Int = 48, act: () -> Unit) = Box(
    Modifier.padding(horizontal = 1.dp, vertical = if (size > 40) 3.dp else 0.dp).size(if (size > 40) 46.dp else 48.dp, size.dp).clip(RoundedCornerShape(12.dp)).background(if (on) l.sel else Color.Transparent)
        .clickable(role = Role.Button, onClick = act).semantics { contentDescription = says; selected = on },
    contentAlignment = Alignment.Center,
) { if (sign != null) Sign(sign, null, if (on) l.ac else l.tx) else Text(word ?: "", fontSize = 17.sp, fontWeight = FontWeight.Medium, color = if (on) l.ac else l.tx) }

/** The keys a phone's keyboard doesn't have; on a narrow screen in two rows. */
@Composable
private fun KeyRow() = Surface(color = l.bg, contentColor = l.tx) {
    if (LocalConfiguration.current.screenWidthDp < 600) Column(Modifier.padding(vertical = 5.dp), Arrangement.spacedBy(5.dp)) {
        Line { First() }
        Line { Rest() }
    } else Box(Modifier.padding(vertical = 5.dp)) { Line { First(); Rest() } }
}

@Composable
private fun Line(keys: @Composable () -> Unit) =
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 6.dp), Arrangement.spacedBy(5.dp, Alignment.CenterHorizontally)) { keys() }

@Composable
private fun First() {
    Cap("Esc") { Desktop.press(1) }
    Cap("Tab") { Desktop.press(15) }
    listOf("Ctrl" to Keys.CTRL, "Shift" to Keys.SHIFT, "Alt" to Keys.ALT).forEach { (s, k) -> Cap(s, held = Desktop.held[k]) { Desktop.hold(k) } }
    Cap("Del", again = true) { Desktop.press(111) }
    Cap("Win") { Desktop.press(Keys.WIN) }
}

@Composable
private fun Rest() {
    Cap("←", t("Stânga", "Left"), again = true) { Desktop.press(105) }
    Cap("↑", t("Sus", "Up"), again = true) { Desktop.press(103) }
    Cap("↓", t("Jos", "Down"), again = true) { Desktop.press(108) }
    Cap("→", t("Dreapta", "Right"), again = true) { Desktop.press(106) }
    // Excel: edit the cell, $ in a formula; the macros and their editor.
    Cap("F2") { Desktop.press(60) }
    Cap("F4") { Desktop.press(62) }
    Cap("F5") { Desktop.press(63) }
    Cap("F8") { Desktop.press(66) }
    Cap(t("Macro", "Macros"), "Alt F8") { Desktop.chord(Keys.ALT, 66) }
    Cap("VBA", "Alt F11") { Desktop.chord(Keys.ALT, 87) }
    Cap("Home") { Desktop.press(102) }
    Cap("End") { Desktop.press(107) }
    Cap("PgUp", again = true) { Desktop.press(104) }
    Cap("PgDn", again = true) { Desktop.press(109) }
    listOf("F1" to 59, "F3" to 61, "F6" to 64, "F7" to 65, "F9" to 67, "F10" to 68, "F11" to 87, "F12" to 88).forEach { (s, k) -> Cap(s) { Desktop.press(k) } }
}

/** A key that acts at once and, for some, again and again while it is held. */
@Composable
private fun Cap(label: String, says: String? = null, held: Desktop.Held? = null, again: Boolean = false, act: () -> Unit) {
    val now by rememberUpdatedState(act)
    val on = held != null && held != Desktop.Held.No
    Box(
        Modifier.height(42.dp).widthIn(min = 46.dp).clip(RoundedCornerShape(9.dp)).background(if (held == Desktop.Held.Yes) l.ac else if (on) l.sel else l.sf)
            .semantics { role = Role.Button; selected = on; if (says != null) contentDescription = says; onClick { now(); true } }
            .pointerInput(again) {
                coroutineScope {
                    awaitEachGesture {
                        awaitFirstDown()
                        var rep: Job? = null
                        if (again) { now(); rep = launch { delay(420); while (true) { now(); delay(55) } } }
                        val u = waitForUpOrCancellation()
                        rep?.cancel()
                        // A swipe along the row isn't a key.
                        if (!again && u != null) now()
                    }
                }
            }.padding(horizontal = 11.dp),
        contentAlignment = Alignment.Center,
    ) { Text(label, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1, color = if (held == Desktop.Held.Yes) l.on else if (on) l.ac else l.tx) }
}

@Composable
private fun Help() = Box(Modifier.fillMaxSize().background(Color(0x99000000)).clickable { Desktop.helped() }, contentAlignment = Alignment.Center) {
    Card(Modifier.padding(20.dp).widthIn(max = 520.dp)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(13.dp)) {
            Text(t("Cum se folosește", "How to use it"), fontSize = 20.sp, fontWeight = FontWeight.Medium)
            listOf(
                t("Atingi", "Tap") to t("click", "click"),
                t("Ții apăsat", "Hold") to t("click dreapta", "right click"),
                t("Tragi cu un deget", "Drag one finger") to t("selectezi sau muți", "select or move"),
                t("Tragi cu două degete", "Drag two fingers") to t("derulezi", "scroll"),
                t("Depărtezi degetele", "Spread two fingers") to t("mărești", "zoom in"),
            ).forEach { (a, b) -> Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp)) { Text(a, Modifier.weight(1f)); Text(b, Modifier.weight(1f), color = l.mu) } }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Sign(Icons.mouse, null, l.ac)
                Text(t("Cu Mouse, degetul mută săgeata, ca pe touchpad.", "With Mouse, the finger moves the pointer, like a touchpad."), color = l.mu, fontSize = 15.sp)
            }
            Press("OK", main = true, modifier = Modifier.align(Alignment.End)) { Desktop.helped() }
        }
    }
}
