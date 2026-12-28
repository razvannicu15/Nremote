package ro.noraz.nremote

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

class Tones(
    val bg: Color, val sf: Color, val ln: Color, val tx: Color, val mu: Color, val ac: Color, val on: Color,
    val sel: Color, val ok: Color, val sl: Color, val dg: Color,
)

private fun c(v: Long) = Color(0xFF000000 or v)
val Light = Tones(c(0xF3F5F9), c(0xFFFFFF), c(0xDFE4EC), c(0x17202C), c(0x566273), c(0x0F56C4), c(0xFFFFFF), c(0xD6E4FA), c(0x1B7040), c(0x855400), c(0xB3202A))
val Dark = Tones(c(0x111418), c(0x1A1E24), c(0x2D333C), c(0xE7EBF0), c(0xA3AEBC), c(0x8DB5FF), c(0x0A1A36), c(0x29416C), c(0x67D095), c(0xE8B860), c(0xFF9A94))
val LocalTones = staticCompositionLocalOf { Light }
val l: Tones @Composable get() = LocalTones.current

@Composable
fun Look(dark: Boolean, content: @Composable () -> Unit) {
    val x = if (dark) Dark else Light
    val m = if (dark) darkColorScheme() else lightColorScheme()
    // Lines close together and letters as the font has them: large text sizes need the room.
    val y = Typography()
    val type = y.copy(
        bodyLarge = y.bodyLarge.copy(letterSpacing = 0.sp, lineHeight = 1.3.em),
        bodyMedium = y.bodyMedium.copy(letterSpacing = 0.sp, lineHeight = 1.3.em),
        labelLarge = y.labelLarge.copy(letterSpacing = 0.sp, lineHeight = 1.3.em),
        headlineSmall = y.headlineSmall.copy(lineHeight = 1.25.em),
    )
    MaterialTheme(typography = type, colorScheme = m.copy(
        primary = x.ac, onPrimary = x.on, background = x.bg, onBackground = x.tx, surface = x.sf, onSurface = x.tx,
        onSurfaceVariant = x.mu, outline = x.mu, outlineVariant = x.ln, error = x.dg, surfaceTint = x.sf,
        surfaceContainerHigh = x.sf, surfaceContainerLow = x.sf, surfaceContainerHighest = x.bg, surfaceContainer = x.sf,
    )) { CompositionLocalProvider(LocalTones provides x, content = content) }
}

/** Line icons, drawn as in the design. */
private fun lines(vararg d: String, w: Float = 1.9f, size: Float = 24f, wide: Float = size): ImageVector {
    val b = ImageVector.Builder(defaultWidth = wide.dp, defaultHeight = size.dp, viewportWidth = wide, viewportHeight = size)
    d.forEach { b.addPath(addPathNodes(it), stroke = SolidColor(Color.Black), strokeLineWidth = w, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) }
    return b.build()
}

object Icons {
    val logo = lines("M4 4h18a2 2 0 0 1 2 2v11a2 2 0 0 1 -2 2h-18a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2z", "M9 23h8", "M9 15V8l8 7V8", size = 26f)
    val finger = lines("M10 13a17 17 0 0 1 24 0", "M7 24a15 15 0 0 1 30 0c0 3 0 5 -0.8 8", "M13 33c1 -3 1 -6 1 -9a8 8 0 0 1 16 0c0 5 -0.5 9 -2 13", "M22 24c0 6 -1 10 -3 14", w = 2.6f, size = 44f)
    val add = lines("M12 5v14", "M5 12h14")
    val settings = lines("M4 7h9", "M18.5 7h1.5", "M4 17h1.5", "M11 17h9", "M13.5 7a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0", "M5.5 17a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0")
    val back = lines("M20 12H5", "M11 5l-7 7 7 7")
    val power = lines("M12 3v9", "M6.8 7a8 8 0 1 0 10.4 0", w = 2.1f)
    val open = lines("M3 7a2 2 0 0 1 2 -2h5l2 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2z", w = 2.1f)
    val again = lines("M20 11a8 8 0 1 0 -2.3 6.3", "M20.5 5v6h-6")
    val sun = lines("M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0", "M12 3v1.5", "M12 19.5v1.5", "M3 12h1.5", "M19.5 12h1.5", "M5.6 5.6l1.1 1.1", "M17.3 17.3l1.1 1.1", "M18.4 5.6l-1.1 1.1", "M6.7 17.3l-1.1 1.1")
    val moon = lines("M20 14.5A8.5 8.5 0 1 1 9.500 4a7 7 0 0 0 10.500 10.500z")
    val more = lines("M12 5v0.01", "M12 12v0.01", "M12 19v0.01", w = 3.6f)
    val close = lines("M6 6l12 12", "M18 6L6 18")
    val pc = lines("M4 4h16a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2z", "M8 20h8")
    val hand = lines("M9 12.500V5.500a1.500 1.500 0 0 1 3 0V11", "M12 11V9.500a1.500 1.500 0 0 1 3 0V11.500", "M15 11.500V10.500a1.500 1.500 0 0 1 3 0V15a6 6 0 0 1 -6 6h-0.500a6 6 0 0 1 -4.800 -2.400L4.300 15a1.500 1.500 0 0 1 2.300 -1.900L9 15.500")
    val mouse = lines("M12 3a5.500 5.500 0 0 1 5.500 5.500v7a5.500 5.500 0 0 1 -11 0v-7A5.500 5.500 0 0 1 12 3z", "M12 7v3.500")
    val keyboard = lines("M4 6h16a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2z", "M6 10v0.010", "M10 10v0.010", "M14 10v0.010", "M18 10v0.010", "M8 14h8")
    val fit = lines("M4 9V6a2 2 0 0 1 2 -2h3", "M15 4h3a2 2 0 0 1 2 2v3", "M20 15v3a2 2 0 0 1 -2 2h-3", "M9 20H6a2 2 0 0 1 -2 -2v-3")
    val screens = lines("M3 6h7a1 1 0 0 1 1 1v7a1 1 0 0 1 -1 1h-7a1 1 0 0 1 -1 -1v-7a1 1 0 0 1 1 -1z", "M14 6h7a1 1 0 0 1 1 1v7a1 1 0 0 1 -1 1h-7a1 1 0 0 1 -1 -1v-7a1 1 0 0 1 1 -1z", "M5 19h14")
    val dots = lines("M5 12h0.010", "M12 12h0.010", "M19 12h0.010", w = 3.200f)
    val phone = lines("M9 2h6a2 2 0 0 1 2 2v16a2 2 0 0 1 -2 2h-6a2 2 0 0 1 -2 -2v-16a2 2 0 0 1 2 -2z", "M11 19h2")
    val up = lines("M19 5v8H6", "M10 8.5L5.5 13l4.5 4.5")
    val disk = lines("M5 6h14a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-8a2 2 0 0 1 2 -2z", "M7 14h4", "M17 14v0.01")
    val check = lines("M6 12.500l4 4 8 -8.5", w = 2.4f)
    val rename = lines("M4 20l1 -4L16 5l3 3L8 19z", "M13 20h7")
    val fresh = lines("M3 7a2 2 0 0 1 2 -2h5l2 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2H5a2 2 0 0 1 -2 -2z", "M12 11.500v5", "M9.5 14h5")
    val delete = lines("M4 7h16", "M9 7V4h6v3", "M6 7l1 13h10l1 -13")
    private const val COPY = "M10 7h7a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-7a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2z"
    private const val MOVE = "M5 7a2 2 0 0 1 2 -2h5l2 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2H7a2 2 0 0 1 -2 -2z"
    private val ways = listOf(
        listOf("M33 6v11", "M29.5 13.500L33 17l3.5 -3.5"), listOf("M33 17V6", "M29.5 9.500L33 6l3.5 3.5"),
        listOf("M27.5 12h11", "M35 8.500L38.5 12l-3.5 3.5"), listOf("M38.5 12h-11", "M31 8.500L27.5 12l3.5 3.5"),
    )
    /** 0 down, 1 up, 2 right, 3 left: where the copy goes. */
    val copy = ways.map { lines(COPY, "M12 3.500h9a2 2 0 0 1 2 2V17", *it.toTypedArray(), wide = 40f) }
    val move = ways.map { lines(MOVE, *it.toTypedArray(), wide = 40f) }
    val folder: ImageVector = ImageVector.Builder(defaultWidth = 30.dp, defaultHeight = 26.dp, viewportWidth = 32f, viewportHeight = 28f)
        .addPath(addPathNodes("M2 5a3 3 0 0 1 3 -3h7l3 4h12a3 3 0 0 1 3 3v14a3 3 0 0 1 -3 3H5a3 3 0 0 1 -3 -3z"), fill = SolidColor(Color(0xFFE3A21A))).build()
}

@Composable
fun Sign(i: ImageVector, says: String?, tint: Color = l.tx, size: Dp? = null) =
    Icon(i, says, if (size != null) Modifier.size(size) else Modifier, tint)

/** The one thing to do with a row: a round button with a sign on it. */
@Composable
fun Round(i: ImageVector, says: String, main: Boolean, onClick: () -> Unit) = androidx.compose.material3.OutlinedIconButton(
    onClick, Modifier.size(48.dp),
    colors = androidx.compose.material3.IconButtonDefaults.outlinedIconButtonColors(containerColor = if (main) l.sel else Color.Transparent, contentColor = if (main) l.ac else l.tx),
    border = if (main) null else BorderStroke(1.dp, l.ln),
) { Sign(i, says, if (main) l.ac else l.tx) }

@Composable
fun Tap(i: ImageVector, says: String, tint: Color = l.tx, onClick: () -> Unit) = IconButton(onClick, Modifier.size(48.dp)) { Sign(i, says, tint) }

@Composable
fun Press(label: String, main: Boolean = false, danger: Boolean = false, enabled: Boolean = true, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val bg = if (danger) Color(0xFFB3202A) else if (main) l.ac else Color.Transparent
    val fg = if (danger) Color.White else if (main) l.on else l.tx
    OutlinedButton(
        onClick, modifier.height(44.dp), enabled = enabled,
        colors = ButtonDefaults.outlinedButtonColors(bg, fg, bg.copy(alpha = bg.alpha * 0.45f), fg.copy(alpha = 0.5f)),
        border = if (main || danger) null else BorderStroke(1.dp, l.ln),
        contentPadding = PaddingValues(horizontal = 20.dp),
    ) { Text(label, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1) }
}
