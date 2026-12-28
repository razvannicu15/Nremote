package ro.noraz.nremote

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private fun size(n: Long): String {
    if (n < 1024) return "$n B"
    var v = n / 1024.0
    for (u in listOf("KB", "MB", "GB")) {
        if (v < 1024 || u == "GB") return String.format(if (Model.en) Locale.ENGLISH else Locale.forLanguageTag("ro"), if (v < 10) "%.1f %s" else "%.0f %s", v, u)
        v /= 1024
    }
    return ""
}

private val day = SimpleDateFormat("dd.MM.yyyy  HH:mm", Locale.ROOT)

private fun tone(name: String) = when (name.substringAfterLast('.', "").lowercase()) {
    "pdf" -> 0xFFC93A3A
    "zip", "rar", "7z", "gz", "tar", "iso" -> 0xFFB27A10
    "xls", "xlsx", "csv", "ods" -> 0xFF1D8048
    "jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "svg" -> 0xFF1A8F7A
    "mp4", "mkv", "avi", "mov", "mp3", "wav", "m4a", "flac", "ogg" -> 0xFF8A45C7
    "doc", "docx", "odt", "rtf" -> 0xFF2563C9
    else -> 0xFF5B6B80
}

/** Two panels, as in Ncommander: the PC and the phone. The arrow shows where a copy goes. */
@Composable
fun Files(act: MainActivity) {
    val leave = { Model.screen = Model.Screen.List }
    BackHandler {
        val p = Model.panes[Model.active]
        val up = Model.above(p)
        if (up != null) Model.load(Model.active, up) else leave()
    }
    var naming by remember { mutableStateOf<String?>(null) }
    var making by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<Set<String>?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val beside = maxWidth >= 600.dp || maxWidth > maxHeight
        val low = maxHeight < 480.dp
        Column(Modifier.fillMaxSize()) {
            if (beside) Row(Modifier.weight(1f)) {
                Panel(0, act, leave, Modifier.weight(1f).fillMaxHeight())
                Box(Modifier.width(1.dp).fillMaxHeight().background(l.ln))
                Panel(1, act, null, Modifier.weight(1f).fillMaxHeight())
            } else {
                Panel(0, act, leave, Modifier.weight(1f).fillMaxWidth())
                Panel(1, act, null, Modifier.weight(1f).fillMaxWidth())
            }
            Model.job?.let { j ->
                Row(Modifier.fillMaxWidth().background(l.sf).padding(start = 20.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).padding(vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row {
                            Text(j.file.ifEmpty { t("Pregătesc...", "Preparing...") }, Modifier.weight(1f), fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text("${j.pct}%", fontSize = 14.sp, color = l.mu)
                        }
                        LinearProgressIndicator({ j.pct / 100f }, Modifier.fillMaxWidth().height(6.dp).clip(CircleShape), color = l.ac, trackColor = l.ln, gapSize = 0.dp, drawStopIndicator = {})
                    }
                    Tap(Icons.close, t("Oprește", "Stop"), l.mu) { Model.stopCopy() }
                }
            }
            val a = Model.panes[Model.active]
            val b = Model.panes[1 - Model.active]
            val free = Model.job == null
            val some = free && a.marks.isNotEmpty()
            val way = if (beside) 2 + Model.active else Model.active
            val names = listOf(t("Copiază", "Copy"), t("Mută", "Move"), t("Redenumește", "Rename"), t("Nou", "New"), t("Șterge", "Delete"))
            val (text, wide) = fit(names, this@BoxWithConstraints.maxWidth)
            Row(Modifier.fillMaxWidth().height(if (low) 56.dp else 68.dp)) {
                val copy = { m: Boolean -> act.mayNotify(); Model.copy(m) }
                Key(Icons.copy[way], names[0], text, wide[0], some && b.path.isNotEmpty()) { copy(false) }
                Key(Icons.move[way], names[1], text, wide[1], some && b.path.isNotEmpty()) { copy(true) }
                Key(Icons.rename, names[2], text, wide[2], free && a.marks.size == 1) { naming = a.marks.first() }
                Key(Icons.fresh, names[3], text, wide[3], free && a.path.isNotEmpty() && a.error == null) { making = true }
                Key(Icons.delete, names[4], text, wide[4], some, l.dg) { deleting = a.marks }
            }
        }
    }
    naming?.let { n -> NameDialog(t("Redenumește", "Rename"), n, true, { naming = null }) { Model.renameFile(n, it) } }
    if (making) NameDialog(t("Folder nou", "New folder"), "", false, { making = false }) { Model.makeFolder(it) }
    deleting?.let { m ->
        val what = if (m.size == 1) m.first() else t("${m.size} elemente", "${m.size} items")
        Sure(t("Ștergi $what?", "Delete $what?"), t("Se șterge definitiv.", "This cannot be undone."), t("Șterge", "Delete"), { deleting = null }) { Model.delete(m) }
    }
    Model.clash?.let { c ->
        AlertDialog(
            { Model.answer(null) }, containerColor = l.sf,
            title = { Text(if (c.count == 1) t("Un fișier există deja", "One file already exists") else t("${c.count} fișiere există deja", "${c.count} files already exist"), fontSize = 20.sp, fontWeight = FontWeight.Medium) },
            text = { Text(t("Cu alt conținut decât cele copiate.", "With other content than the copied ones."), fontSize = 15.sp) },
            confirmButton = { Press(t("Înlocuiește", "Replace"), main = true) { Model.answer(true) } },
            dismissButton = {
                Row {
                    TextButton({ Model.answer(null) }, Modifier.height(44.dp)) { Text(t("Renunță", "Cancel"), color = l.tx) }
                    TextButton({ Model.answer(false) }, Modifier.height(44.dp)) { Text(t("Sari peste", "Skip"), color = l.tx) }
                }
            },
        )
    }
}

/** As in Ncommander: one text size for all five, and longer words get more room. */
@Composable
private fun fit(names: List<String>, width: Dp): Pair<TextUnit, List<Float>> {
    val m = rememberTextMeasurer()
    val style = LocalTextStyle.current.copy(fontWeight = FontWeight.Medium)
    val d = LocalDensity.current
    return remember(names, width, d, style) {
        with(d) {
            var size = 12.sp.toDp()
            while (true) {
                val w = names.map { maxOf(m.measure(it, style.copy(fontSize = size.toSp()), maxLines = 1).size.width.toDp() + 10.dp, 48.dp) }
                val sum = w.fold(0.dp) { a, b -> a + b }
                if (sum <= width || size <= 9.dp) return@with size.toSp() to w.map { (it + (width - sum) / names.size).value.coerceAtLeast(1f) }
                size -= 0.25.dp
            }
            @Suppress("UNREACHABLE_CODE") error("")
        }
    }
}

@Composable
private fun RowScope.Key(i: ImageVector, label: String, text: TextUnit, wide: Float, enabled: Boolean, color: Color = l.tx, onClick: () -> Unit) = Column(
    Modifier.weight(wide).fillMaxHeight().alpha(if (enabled) 1f else 0.38f).clickable(enabled, role = Role.Button, onClick = onClick),
    verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically), horizontalAlignment = Alignment.CenterHorizontally,
) {
    Sign(i, null, color)
    Text(label, color = color, fontSize = text, fontWeight = FontWeight.Medium, maxLines = 1, softWrap = false)
}

@Composable
private fun Panel(n: Int, act: MainActivity, back: (() -> Unit)?, modifier: Modifier) {
    val p = Model.panes[n]
    val phone = p.id.isEmpty()
    val name = if (phone) t("Telefon", "Phone") else Model.pcs.find { it.id == p.id }?.name ?: ""
    val on = Model.active == n
    Column(modifier.background(l.sf)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(l.ln))
        Row(
            Modifier.fillMaxWidth().height(IntrinsicSize.Min).background(if (on) l.sel else Color.Transparent).clickable { Model.active = n }.semantics { selected = on },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.width(4.dp).fillMaxHeight().background(if (on) l.ac else Color.Transparent))
            if (back != null) Tap(Icons.back, t("Înapoi", "Back"), onClick = back)
            else Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) { Sign(if (phone) Icons.phone else Icons.pc, null, size = 22.dp) }
            Column(Modifier.weight(1f).heightIn(min = 52.dp).padding(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 5.dp), verticalArrangement = Arrangement.Center) {
                Text(name, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val path = Model.crumbs(p)
                if (path.isNotEmpty()) Text(path, fontSize = 13.sp, color = l.mu, maxLines = 1, overflow = TextOverflow.StartEllipsis)
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                phone && !Model.allowed() -> Say(t("Ca să vezi și să trimiți fișierele de pe telefon, permite accesul la ele.", "To see and send the files on the phone, allow access to them."), t("Permite", "Allow")) {
                    if (android.os.Build.VERSION.SDK_INT < 30) return@Say act.mayFiles()
                    val u = Uri.parse("package:${act.packageName}")
                    try { act.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, u)) } catch (_: Exception) { act.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)) }
                }
                p.error != null -> Say(p.error, t("Reîncearcă", "Try again"), { if (!phone && p.error == Model.plain("refused")) PinWay(p.id) { Model.load(n) } }) { Model.load(n) }
                else -> Rows(n, p)
            }
            if (p.loading) {
                // Only when it takes long enough to be noticed.
                var show by remember(p.path) { mutableStateOf(false) }
                // Someone at that PC may have to say yes first.
                var long by remember(p.path) { mutableStateOf(false) }
                LaunchedEffect(p.path) { kotlinx.coroutines.delay(400); show = true; kotlinx.coroutines.delay(2600); long = true }
                if (show && p.items.isEmpty()) Column(Modifier.align(Alignment.Center).padding(24.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                    CircularProgressIndicator(Modifier.size(28.dp), color = l.ac, strokeWidth = 2.5.dp)
                    if (long && !phone) Text(t("Se așteaptă răspuns de la PC", "Waiting for an answer from the PC"), color = l.mu, fontSize = 15.sp, textAlign = TextAlign.Center)
                    if (long && !phone) PinWay(p.id) {}
                }
            }
        }
    }
}

@Composable
private fun Say(text: String, button: String, more: @Composable () -> Unit = {}, onClick: () -> Unit) = Column(
    Modifier.fillMaxSize().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically), horizontalAlignment = Alignment.CenterHorizontally,
) {
    Text(text, color = l.mu, fontSize = 15.sp, textAlign = TextAlign.Center, style = LocalTextStyle.current.copy(lineBreak = LineBreak.Heading))
    Press(button, onClick = onClick)
    more()
}

@Composable
private fun Rows(n: Int, p: Pane) {
    val list = remember(p.id, p.path) { androidx.compose.foundation.lazy.LazyListState() }
    val up = Model.above(p)
    LazyColumn(Modifier.fillMaxSize(), list) {
        if (up != null) item(key = "..") {
            Row(
                Modifier.fillMaxWidth().height(48.dp).clickable { Model.active = n; Model.load(n, up) }.semantics { contentDescription = t("Folderul de deasupra", "Parent folder") }.padding(start = 20.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                Sign(Icons.up, null, l.mu)
                Text("..", fontWeight = FontWeight.Bold, color = l.mu)
            }
            Box(Modifier.fillMaxWidth().height(1.dp).background(l.ln))
        }
        items(p.items, key = { (if (it.dir) "d" else "f") + (it.root ?: it.name) }) { x ->
            val sel = x.name in p.marks
            Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).background(if (sel) l.sel else Color.Transparent), verticalAlignment = Alignment.CenterVertically) {
                val open = { Model.enter(n, x) }
                val mark = { Model.mark(n, x) }
                Box(
                    Modifier.size(64.dp, 56.dp).clickable(onClick = if (x.root != null) open else mark).semantics { contentDescription = t("Selectează ", "Select ") + x.name; selected = sel },
                    contentAlignment = Alignment.Center,
                ) {
                    when {
                        sel -> Box(Modifier.size(30.dp).clip(CircleShape).background(l.ac), contentAlignment = Alignment.Center) { Sign(Icons.check, null, l.on, 22.dp) }
                        x.root != null -> Sign(Icons.disk, null, l.mu, 28.dp)
                        x.dir -> Sign(Icons.folder, null, Color.Unspecified)
                        else -> Box(Modifier.size(24.dp, 30.dp).clip(RoundedCornerShape(4.dp)).background(Color(tone(x.name))), contentAlignment = Alignment.Center) {
                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) { repeat(3) { Box(Modifier.size(if (it == 2) 7.dp else 12.dp, 2.dp).background(Color.White)) } }
                        }
                    }
                }
                Column(Modifier.weight(1f).heightIn(min = 56.dp).clickable(onClick = if (x.dir) open else mark).padding(end = 16.dp, top = 6.dp, bottom = 6.dp), verticalArrangement = Arrangement.Center) {
                    Text(x.name, fontSize = 15.sp, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    val info = when {
                        x.root != null -> size(x.size) + t(" liber", " free")
                        x.dir -> day.format(Date(x.time * 1000))
                        else -> size(x.size) + "  ·  " + day.format(Date(x.time * 1000))
                    }
                    Text(info, fontSize = 13.sp, color = l.mu, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            Box(Modifier.fillMaxWidth().height(1.dp).background(l.ln))
        }
    }
}
