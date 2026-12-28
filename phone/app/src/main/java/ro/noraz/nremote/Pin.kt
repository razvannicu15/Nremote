package ro.noraz.nremote

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

/** For who knows the PIN of a PC and doesn't want to wait for its yes. Nothing, if it has none. */
@Composable
fun PinWay(id: String, inside: () -> Unit) {
    var has by remember(id) { mutableStateOf(false) }
    var open by remember(id) { mutableStateOf(false) }
    LaunchedEffect(id) { has = try { core("pin", "id" to id, "pin" to "") == "has" } catch (_: Refused) { false } }
    if (has) Press(t("Scrie PIN-ul", "Type the PIN")) { open = true }
    if (open) PinDialog(id, { open = false }) { open = false; inside() }
}

@Composable
private fun PinDialog(id: String, close: () -> Unit, inside: () -> Unit) {
    var v by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var wrong by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val go = {
        if (v.length >= 6 && !busy) {
            busy = true
            Model.scope.launch {
                val a = try { core("pin", "id" to id, "pin" to v) } catch (_: Refused) { "" }
                busy = false
                if (a == "yes") return@launch inside()
                v = ""
                wrong = when (a) {
                    "no" -> t("PIN greșit.", "Wrong PIN.")
                    "wait" -> t("Prea multe încercări. Încearcă peste o oră.", "Too many tries. Try again in an hour.")
                    else -> t("PC-ul nu răspunde.", "The PC doesn't answer.")
                }
            }
        }
    }
    AlertDialog(
        close, containerColor = l.sf,
        title = { Text(t("PIN-ul PC-ului", "The PC's PIN"), fontSize = 20.sp, fontWeight = FontWeight.Medium) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    v, { s -> v = s.filter { it in '0'..'9' }.take(20); wrong = "" }, Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = "PIN" },
                    singleLine = true, isError = wrong.isNotEmpty(), shape = RoundedCornerShape(12.dp), visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword, imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { go() }),
                )
                if (wrong.isNotEmpty()) Text(wrong, color = l.dg, fontSize = 15.sp)
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = { Press("OK", main = true, enabled = v.length >= 6 && !busy, onClick = go) },
        dismissButton = { TextButton(close) { Text(t("Renunță", "Cancel"), color = l.tx) } },
    )
}
