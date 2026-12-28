package ro.noraz.nremote

import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.json.JSONObject

@Composable
fun App(dark: Boolean, act: MainActivity) = Look(dark) {
    Surface(Modifier.fillMaxSize(), color = l.bg, contentColor = l.tx) {
        if (Model.phase == Model.Phase.Open && Model.screen == Model.Screen.Desk) return@Surface DeskScreen(act)
        Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).imePadding()) {
            when {
                Model.phase != Model.Phase.Open -> Door(act)
                !Model.loaded -> {}
                Model.screen == Model.Screen.Settings -> Prefs(act)
                Model.code != null && Model.pcs.isEmpty() -> First()
                Model.screen == Model.Screen.Add -> Add()
                Model.screen == Model.Screen.Files -> Files(act)
                else -> Pcs()
            }
            if (Updates.ask && Model.phase == Model.Phase.Open && Model.job == null) NewVersion()
            Model.note?.let {
                Surface(
                    Modifier.align(Alignment.BottomCenter).padding(horizontal = 16.dp, vertical = 84.dp).widthIn(max = 480.dp).clickable { Model.note = null },
                    shape = RoundedCornerShape(12.dp), color = l.tx, contentColor = l.bg, shadowElevation = 6.dp,
                ) { Text(it, Modifier.padding(horizontal = 18.dp, vertical = 14.dp), fontSize = 15.sp) }
            }
        }
    }
}

/** A new version: now or later. */
@Composable
private fun NewVersion() {
    val ctx = LocalContext.current
    AlertDialog(
        { if (!Updates.busy) Updates.later() }, containerColor = l.sf,
        title = { Text(t("Versiune nouă", "New version"), fontSize = 20.sp, fontWeight = FontWeight.Medium) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(
                    when (Updates.at) {
                        Updates.At.Failed -> t("Nu a mers. Încerci din nou?", "It didn't work. Try again?")
                        Updates.At.Downloading -> t("Se descarcă...", "Downloading...") + " ${Updates.pct}%"
                        Updates.At.Installing -> t("Se instalează. Aplicația se închide singură, apoi o redeschizi.", "Installing. The app closes by itself, then open it again.")
                        else -> t("Actualizezi Nremote la ${Updates.version}?", "Update Nremote to ${Updates.version}?")
                    }, fontSize = 15.sp,
                )
                if (Updates.at == Updates.At.Downloading) LinearProgressIndicator({ Updates.pct / 100f }, Modifier.fillMaxWidth().height(6.dp).clip(CircleShape), color = l.ac, trackColor = l.ln, gapSize = 0.dp, drawStopIndicator = {})
                if (Updates.at == Updates.At.Installing) LinearProgressIndicator(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape), color = l.ac, trackColor = l.ln)
            }
        },
        confirmButton = { if (!Updates.busy) Press(t("Actualizează", "Update"), main = true) { Model.scope.launch { Updates.install(ctx) } } },
        dismissButton = { if (!Updates.busy) TextButton({ Updates.later() }, Modifier.height(44.dp)) { Text(t("Mai târziu", "Later"), color = l.tx) } },
    )
}

@Composable
private fun Center(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
    verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    horizontalAlignment = Alignment.CenterHorizontally, content = content,
)

@Composable
private fun Door(act: MainActivity) = Center {
    Sign(Icons.logo, null, l.ac, 72.dp)
    Text("Nremote", fontSize = 26.sp, fontWeight = FontWeight.Medium)
    Spacer(Modifier.height(72.dp))
    when (Model.phase) {
        Model.Phase.NoLock -> {
            Text(t("Pune întâi un blocaj de ecran pe telefon: amprentă sau PIN.", "Set a screen lock on the phone first: fingerprint or PIN."), color = l.mu, textAlign = TextAlign.Center)
            Press(t("Setări", "Settings"), main = true) { act.startActivity(Intent(Settings.ACTION_SECURITY_SETTINGS)) }
        }
        Model.Phase.Failed -> {
            Text(t("Nu s-a putut deschide.", "It couldn't be opened."), textAlign = TextAlign.Center)
            Text(Model.trouble, color = l.mu, fontSize = 13.sp, textAlign = TextAlign.Center)
            Press(t("Încearcă din nou", "Try again"), main = true) { Model.phase = Model.Phase.Locked; act.unlock() }
            // Forgets this phone's key: it needs a new code afterwards.
            Press(t("Ia de la capăt", "Start over")) { act.startOver() }
        }
        else -> {
            Box(
                Modifier.size(88.dp).clip(CircleShape).background(l.sel).clickable(role = Role.Button) { act.unlock() }.semantics { contentDescription = t("Deblochează", "Unlock") },
                contentAlignment = Alignment.Center,
            ) { Sign(Icons.finger, null, l.ac) }
            Text(t("Atinge ca să deblochezi", "Touch to unlock"), color = l.mu)
            if (Model.trouble.isNotEmpty()) Text(Model.trouble, color = l.dg, fontSize = 15.sp, textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun First() = Center {
    Sign(Icons.logo, null, l.ac, 64.dp)
    Text(t("Codul acestui dispozitiv", "This device's code"), fontSize = 22.sp, fontWeight = FontWeight.Medium)
    Card(Modifier.widthIn(max = 420.dp)) {
        Column(Modifier.fillMaxWidth().padding(vertical = 28.dp, horizontal = 12.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SelectionContainer { Text(Model.code ?: "", fontSize = 32.sp, fontWeight = FontWeight.Medium, fontFamily = FontFamily.Monospace, maxLines = 1) }
            val h = Model.codeLeft / 3600
            Text(
                if (h == 0L) t("Valabil mai puțin de o oră", "Valid for less than an hour") else t("Valabil încă $h ${if (h >= 20) "de ore" else "ore"}", "Valid for $h more hours"),
                color = l.mu,
            )
        }
    }
    Text(t("Scrie-l pe un PC, la Adaugă PC.\nLasă aplicația deschisă până atunci.", "Type it on a PC, under Add PC.\nLeave the app open until then."), color = l.mu, textAlign = TextAlign.Center, style = LocalTextStyle.current.copy(lineBreak = LineBreak.Heading))
    TextButton({ Model.screen = Model.Screen.Settings }) { Text(t("Setări", "Settings"), color = l.ac) }
}

@Composable
fun Card(modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    Surface(modifier, shape = RoundedCornerShape(16.dp), color = l.sf, contentColor = l.tx, border = BorderStroke(1.dp, l.ln), content = content)

@Composable
private fun Rule() = Box(Modifier.fillMaxWidth().height(1.dp).background(l.ln))

@Composable
fun Head(title: String, back: () -> Unit) = Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
    Tap(Icons.back, t("Înapoi", "Back"), onClick = back)
    Text(title, fontSize = 21.sp, fontWeight = FontWeight.Medium, maxLines = 1)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Pcs() {
    var menu by remember { mutableStateOf<Pc?>(null) }
    var naming by remember { mutableStateOf<Pc?>(null) }
    var removing by remember { mutableStateOf<Pc?>(null) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Nremote", Modifier.weight(1f), fontSize = 26.sp, fontWeight = FontWeight.Medium)
            Tap(Icons.add, t("Adaugă PC", "Add PC")) { Model.screen = Model.Screen.Add }
            Tap(Icons.settings, t("Setări", "Settings")) { Model.screen = Model.Screen.Settings }
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).widthIn(max = 640.dp).align(Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Card {
                Column {
                    Model.pcs.forEachIndexed { i, p ->
                        if (i > 0) Rule()
                        PcRow(p) { menu = p }
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
    menu?.let { p ->
        ModalBottomSheet({ menu = null }, containerColor = l.sf, contentColor = l.tx) {
            Column(Modifier.padding(bottom = 16.dp)) {
                Text(p.name, Modifier.padding(horizontal = 24.dp, vertical = 8.dp), fontSize = 19.sp, fontWeight = FontWeight.Medium)
                Choice(t("Redenumește", "Rename"), l.tx) { menu = null; naming = p }
                Choice(t("Elimină", "Remove"), l.dg) { menu = null; removing = p }
            }
        }
    }
    naming?.let { p -> NameDialog(t("Redenumește", "Rename"), p.name, false, { naming = null }) { Model.rename(p, it) } }
    removing?.let { p ->
        Sure(t("Elimini ${p.name}?", "Remove ${p.name}?"), t("Nu va mai avea acces la celelalte dispozitive.", "It will lose access to the other devices."), t("Elimină", "Remove"), { removing = null }) { Model.remove(p) }
    }
}

@Composable
private fun Choice(label: String, color: Color, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(onClick = onClick).padding(horizontal = 24.dp), verticalAlignment = Alignment.CenterVertically) { Text(label, color = color) }

/** The whole row does the obvious thing: opens the desktop of a PC that is on. */
@Composable
private fun PcRow(p: Pc, menu: () -> Unit) {
    val on = p.status == "on"
    val (label, color) = when {
        p.phone -> t("Telefon", "Phone") to l.mu
        on -> t("Pornit", "On") to l.ok
        p.status == "waking" -> t("Se trezește...", "Waking up...") to l.sl
        p.status == "sleep" -> t("În sleep", "Asleep") to l.sl
        p.status == "off" -> t("Oprit", "Off") to l.mu
        else -> t("Fără legătură", "Not reachable") to l.mu
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 76.dp).clickable(enabled = on && !p.phone) { Desktop.open(p) }.padding(start = 20.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(p.name, fontSize = 17.sp, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val full = on || p.status == "waking"
                Box(Modifier.size(10.dp).clip(CircleShape).then(if (full) Modifier.background(color) else Modifier.border(2.dp, color, CircleShape)))
                Text(label + if (p.relay) t(", prin releu", ", via relay") else "", fontSize = 14.sp, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (!p.phone) when {
            on -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Round(Icons.pc, t("Conectare ", "Connect ") + p.name, true) { Desktop.open(p) }
                Round(Icons.open, t("Fișiere ", "Files ") + p.name, false) { Model.files(p) }
            }
            p.status == "waking" -> Box(Modifier.size(48.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(24.dp), color = l.sl, strokeWidth = 2.5.dp) }
            else -> Round(Icons.power, t("Pornește ", "Wake ") + p.name, false) { Model.wake(p) }
        }
        Tap(Icons.more, t("Opțiuni ", "Options ") + p.name, l.mu, menu)
    }
}

@Composable
fun Sure(title: String, text: String, yes: String, close: () -> Unit, act: () -> Unit) = AlertDialog(
    close, containerColor = l.sf,
    title = { Text(title, fontSize = 20.sp, fontWeight = FontWeight.Medium) },
    text = { Text(text, fontSize = 15.sp) },
    confirmButton = { Press(yes, danger = true) { close(); act() } },
    dismissButton = { TextButton(close, Modifier.height(44.dp)) { Text(t("Renunță", "Cancel"), color = l.tx) } },
)

/** With `stem`, only the part before the extension starts selected. */
@Composable
fun NameDialog(title: String, old: String, stem: Boolean, close: () -> Unit, act: (String) -> Unit) {
    var v by remember { mutableStateOf(TextFieldValue(old, TextRange(0, if (stem && old.lastIndexOf('.') > 0) old.lastIndexOf('.') else old.length))) }
    val good = v.text.isNotBlank() && v.text.none { it == '/' || it == '\\' }
    val focus = remember { FocusRequester() }
    val done = { if (good) { close(); if (v.text.trim() != old) act(v.text.trim()) } }
    AlertDialog(
        close, containerColor = l.sf,
        title = { Text(title, fontSize = 20.sp, fontWeight = FontWeight.Medium) },
        text = {
            OutlinedTextField(v, { v = it }, Modifier.fillMaxWidth().focusRequester(focus), singleLine = true, shape = RoundedCornerShape(12.dp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { done() }))
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = { Press(t("Salvează", "Save"), main = true, enabled = good, onClick = done) },
        dismissButton = { TextButton(close, Modifier.height(44.dp)) { Text(t("Renunță", "Cancel"), color = l.tx) } },
    )
}

@Composable
private fun Add() {
    val leave = { Model.screen = Model.Screen.List }
    BackHandler(onBack = leave)
    var code by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var wrong by remember { mutableStateOf(false) }
    val clean = code.uppercase().filter { it.isLetterOrDigit() }
    fun go(op: String, then: (String) -> Unit) {
        busy = true
        wrong = false
        Model.scope.launch {
            try { then(core(op, "code" to clean).toString()) } catch (_: Refused) { wrong = true; found = null }
            busy = false
        }
    }
    Column(Modifier.fillMaxSize()) {
        Head(t("Adaugă PC", "Add PC"), leave)
        Column(Modifier.align(Alignment.CenterHorizontally).widthIn(max = 480.dp).verticalScroll(rememberScrollState()).padding(20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            val f = found
            if (f == null) {
                Text(t("Codul de pe PC-ul nou", "The new PC's code"))
                OutlinedTextField(
                    code, { code = it.uppercase().take(11); wrong = false }, Modifier.fillMaxWidth().semantics { contentDescription = t("Cod", "Code") },
                    placeholder = { Text("XXXXX-XXXXX", fontSize = 24.sp, fontFamily = FontFamily.Monospace, color = l.mu) },
                    textStyle = androidx.compose.ui.text.TextStyle(fontSize = 24.sp, fontFamily = FontFamily.Monospace, color = l.tx), singleLine = true, isError = wrong, shape = RoundedCornerShape(12.dp),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                )
                if (wrong) Text(t("Codul nu răspunde. Verifică-l; PC-ul trebuie să fie pornit.", "The code doesn't answer. Check it; the PC must be on."), color = l.dg, fontSize = 15.sp)
                Press(if (busy) t("Caut...", "Looking...") else t("Caută", "Find"), main = true, enabled = clean.length == 10 && !busy, modifier = Modifier.fillMaxWidth()) { go("peek") { found = it } }
            } else {
                Text(t("Adaugi acest PC?", "Add this PC?"), color = l.mu)
                Text(f, fontSize = 24.sp, fontWeight = FontWeight.Medium)
                Press(t("Adaugă", "Add"), main = true, enabled = !busy, modifier = Modifier.fillMaxWidth()) { go("add") { leave() } }
            }
        }
    }
}

@Composable
private fun Prefs(act: MainActivity) {
    val leave = { Model.screen = Model.Screen.List }
    BackHandler(onBack = leave)
    val scope = rememberCoroutineScope()
    var version by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { version = (core("site") as JSONObject).getString("version") }
    Column(Modifier.fillMaxSize()) {
        Head(t("Setări", "Settings"), leave)
        Column(Modifier.align(Alignment.CenterHorizontally).widthIn(max = 640.dp).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Card {
                Column {
                    Line(t("Limbă", "Language")) {
                        Two(Model.en, { Model.language(it) }, "Română", "English") { second -> Text(if (second) "EN" else "RO", fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1) }
                    }
                    Rule()
                    val dark = Model.dark ?: androidx.compose.foundation.isSystemInDarkTheme()
                    Line(t("Temă", "Theme")) {
                        Two(dark, { Model.theme(it) }, t("Deschisă", "Light"), t("Întunecată", "Dark")) { second -> Sign(if (second) Icons.moon else Icons.sun, null, size = 22.dp) }
                    }
                    Rule()
                    Line(t("Cere amprenta", "Ask for fingerprint")) { Switch(Model.guarded, { act.guard(it) }, Modifier.semantics { contentDescription = t("Cere amprenta", "Ask for fingerprint") }) }
                    Rule()
                    val (word, color) = when (Updates.at) {
                        Updates.At.Checking -> t("Caut...", "Checking...") to l.mu
                        Updates.At.Downloading -> t("Descarc", "Downloading") + " ${Updates.pct}%" to l.mu
                        Updates.At.Installing -> t("Se instalează...", "Installing...") to l.mu
                        Updates.At.Ready -> t("E una nouă: ${Updates.version}", "There is a new one: ${Updates.version}") to l.ac
                        Updates.At.Failed -> t("Nu a mers", "It didn't work") to l.dg
                        Updates.At.Latest -> t("Ai ultima versiune", "Up to date") to l.ok
                        Updates.At.Idle -> null to l.mu
                    }
                    Line(t("Versiune", "Version") + " $version", word, color) {
                        when (Updates.at) {
                            Updates.At.Ready -> Press(t("Instalează", "Install"), main = true) { Updates.ask = true }
                            Updates.At.Checking, Updates.At.Downloading, Updates.At.Installing -> CircularProgressIndicator(Modifier.padding(12.dp).size(24.dp), color = l.ac, strokeWidth = 2.5.dp)
                            else -> Round(Icons.again, t("Caută o versiune nouă", "Look for a new version"), false) { scope.launch { Updates.check(true) } }
                        }
                    }
                }
            }
            Text("by norAz", color = l.mu, fontSize = 14.sp)
        }
    }
}

@Composable
private fun Line(label: String, under: String? = null, color: Color = Color.Unspecified, end: @Composable () -> Unit) =
    Row(Modifier.fillMaxWidth().heightIn(min = 68.dp).padding(start = 20.dp, end = 16.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(label)
            if (under != null) Text(under, fontSize = 14.sp, color = color)
        }
        end()
    }

/** Two choices of the same width; short signs, so the row holds at any text size. */
@Composable
private fun Two(second: Boolean, pick: (Boolean) -> Unit, a: String, b: String, sign: @Composable (Boolean) -> Unit) = Row(Modifier.clip(CircleShape).border(1.dp, l.ln, CircleShape)) {
    listOf(a, b).forEachIndexed { i, s ->
        val on = (i == 1) == second
        Box(
            Modifier.size(60.dp, 44.dp).background(if (on) l.sel else Color.Transparent).clickable(role = Role.RadioButton) { pick(i == 1) }.semantics { selected = on; contentDescription = s },
            contentAlignment = Alignment.Center,
        ) { sign(i == 1) }
    }
}
