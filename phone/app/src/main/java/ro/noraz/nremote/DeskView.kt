package ro.noraz.nremote

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Point
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.text.InputType
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.PointerIcon
import android.view.Surface
import android.view.TextureView
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.FrameLayout
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/** The PC's screens, and everything a hand, a pen, a mouse or a keyboard does on them. */
@SuppressLint("ViewConstructor")
class DeskView(context: Context, private val touched: () -> Unit) : FrameLayout(context) {
    private val dp = resources.displayMetrics.density
    /** The part of the PC's desktop on show, in its points. */
    private val world = Rect()
    private var zoom = 1f
    private var fit = 1f
    /** Where the corner of the world is, in this view. */
    private var ox = 0f
    private var oy = 0f
    /** Hidden at the bottom by the keyboard. */
    private var covered = 0
    private val scale get() = fit * zoom
    private var mouse = false

    init {
        setWillNotDraw(false)
        clipChildren = true
        isFocusable = true
        isFocusableInTouchMode = true
        defaultFocusHighlightEnabled = false
        contentDescription = "Desktop"
    }

    // ---- the picture

    fun arrange() {
        val now = Desktop.shown.associateWith { Desktop.screens[it] }
        val w = Rect()
        now.values.forEachIndexed { i, r -> if (i == 0) w.set(r) else w.union(r) }
        val other = w != world
        world.set(w)
        for (i in childCount - 1 downTo 0) {
            val c = getChildAt(i) as Panel
            if (now[c.display]?.let { it.width() == c.w && it.height() == c.h } != true) removeViewAt(i)
        }
        for ((d, r) in now) {
            if ((0 until childCount).none { (getChildAt(it) as Panel).display == d }) addView(Panel(d, r.width(), r.height()), LayoutParams(r.width(), r.height()))
        }
        if (other) {
            zoom = 1f
            Desktop.pointer.set(world.centerX(), world.centerY())
        }
        place()
    }

    private inner class Panel(val display: Int, val w: Int, val h: Int) : TextureView(context), TextureView.SurfaceTextureListener {
        private var surface: Surface? = null

        init {
            surfaceTextureListener = this
            isOpaque = true
            pivotX = 0f
            pivotY = 0f
        }

        override fun onSurfaceTextureAvailable(t: SurfaceTexture, a: Int, b: Int) { surface = Surface(t).also { Desktop.surface(display, it, w, h) } }
        override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, a: Int, b: Int) {}
        override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
        override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean {
            Desktop.surface(display, null, 0, 0)
            surface?.release()
            return true
        }
    }

    // Screens keep the size they have on the PC, whatever the room here.
    override fun measureChildWithMargins(c: android.view.View, pw: Int, uw: Int, ph: Int, uh: Int) {
        val p = c as Panel
        c.measure(MeasureSpec.makeMeasureSpec(p.w, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(p.h, MeasureSpec.EXACTLY))
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        for (i in 0 until childCount) (getChildAt(i) as Panel).let { it.layout(0, 0, it.w, it.h) }
    }

    override fun onSizeChanged(w: Int, h: Int, ow: Int, oh: Int) { place(); see() }

    fun cover(px: Int) {
        if (px == covered) return
        covered = px
        place()
        if (px > 0) see()
    }

    fun whole() { zoom = 1f; place() }

    private fun place() {
        if (width == 0 || world.isEmpty) return
        fit = minOf(width / world.width().toFloat(), height / world.height().toFloat())
        val (w, h) = world.width() * scale to world.height() * scale
        val room = (height - covered).toFloat()
        ox = if (w <= width) (width - w) / 2 else ox.coerceIn(width - w, 0f)
        oy = if (h <= room) (room - h) / 2 else oy.coerceIn(room - h, 0f)
        for (i in 0 until childCount) {
            val p = getChildAt(i) as Panel
            val r = Desktop.screens.getOrNull(p.display) ?: continue
            p.scaleX = scale
            p.scaleY = scale
            p.translationX = ox + (r.left - world.left) * scale
            p.translationY = oy + (r.top - world.top) * scale
        }
        Desktop.zoomed = zoom > 1.01f
        invalidate()
    }

    /** Moves the picture, as far as it goes; gives back what is left. */
    private fun pan(dx: Float, dy: Float): Pair<Float, Float> {
        val (x, y) = ox to oy
        ox += dx
        oy += dy
        place()
        return dx - (ox - x) to dy - (oy - y)
    }

    /** Keeps the pointer in sight, a little away from the edges. */
    private fun see() {
        val m = 40 * dp
        val (x, y) = sx(Desktop.pointer.x) to sy(Desktop.pointer.y)
        val room = height - covered
        val dx = if (x < m) m - x else if (x > width - m) width - m - x else 0f
        val dy = if (y < m) m - y else if (y > room - m) room - m - y else 0f
        if (dx != 0f || dy != 0f) pan(dx, dy)
    }

    private fun sx(x: Int) = ox + (x - world.left) * scale
    private fun sy(y: Int) = oy + (y - world.top) * scale
    private fun there(x: Float, y: Float) = Point(
        ((x - ox) / scale + world.left).roundToInt().coerceIn(world.left, maxOf(world.left, world.right - 1)),
        ((y - oy) / scale + world.top).roundToInt().coerceIn(world.top, maxOf(world.top, world.bottom - 1)),
    )

    fun pointed(x: Int, y: Int) { Desktop.pointer.set(x, y); invalidate() }

    private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)
    override fun dispatchDraw(c: Canvas) {
        super.dispatchDraw(c)
        val s = Desktop.shape ?: return
        if (!(Desktop.pad || mouse) || world.isEmpty) return
        val k = maxOf(scale, dp * 0.75f)
        val x = sx(Desktop.pointer.x) - s.hot.x * k
        val y = sy(Desktop.pointer.y) - s.hot.y * k
        c.drawBitmap(s.image, null, RectF(x, y, x + s.image.width * k, y + s.image.height * k), smooth)
    }

    // ---- a hand or a pen

    private enum class Doing { Nothing, Maybe, Pressed, Drag, Point, Two, Zoom, Scroll, Done }
    private var doing = Doing.Nothing
    private var x0 = 0f; private var y0 = 0f; private var t0 = 0L
    private var xl = 0f; private var yl = 0f; private var span = 0f; private var span0 = 0f
    private var tapT = 0L; private var tapX = 0f; private var tapY = 0f
    private var again = false
    private var pen = false
    private var wx = 0f; private var wy = 0f
    private var px = 0f; private var py = 0f
    private val long = Runnable { held() }

    private fun aim(x: Float, y: Float) { val p = there(x, y); Desktop.move(p.x, p.y); invalidate() }

    private fun held() {
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        if (Desktop.pad && !pen) { doing = Doing.Pressed } else { aim(x0, y0); Desktop.click(2); doing = Doing.Done }
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (Desktop.at != Desktop.At.On || world.isEmpty) return true
        if (e.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE) {
            mouse = true
            if (e.actionMasked == MotionEvent.ACTION_DOWN) { touched(); requestFocus() }
            aim(e.x, e.y)
            return true
        }
        mouse = false
        val pad = Desktop.pad && !pen
        val slop = (if (pen) 5 else 10) * dp
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                touched()
                requestFocus()
                pen = e.getToolType(0) == MotionEvent.TOOL_TYPE_STYLUS
                x0 = e.x; y0 = e.y; xl = x0; yl = y0; t0 = e.eventTime
                again = t0 - tapT < 300 && (Desktop.pad && !pen || hypot(x0 - tapX, y0 - tapY) < 36 * dp)
                doing = Doing.Maybe
                postDelayed(long, 480)
            }
            MotionEvent.ACTION_POINTER_DOWN -> if (e.pointerCount == 2 && doing != Doing.Done) {
                removeCallbacks(long)
                if (doing == Doing.Drag) Desktop.button(1, false)
                doing = Doing.Two
                xl = (e.getX(0) + e.getX(1)) / 2; yl = (e.getY(0) + e.getY(1)) / 2
                span = hypot(e.getX(0) - e.getX(1), e.getY(0) - e.getY(1)); span0 = span
                x0 = xl; y0 = yl; wx = 0f; wy = 0f
            }
            MotionEvent.ACTION_MOVE -> moved(e, pad, slop)
            MotionEvent.ACTION_POINTER_UP -> {
                if (doing == Doing.Two && e.eventTime - t0 < 350) {
                    if (!Desktop.pad) aim(x0, y0)
                    Desktop.click(2)
                }
                doing = Doing.Done
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(long)
                when (doing) {
                    Doing.Maybe -> {
                        // The second tap of a double click lands where the first did.
                        if (!Desktop.pad || pen) if (again) aim(tapX, tapY) else aim(x0, y0)
                        Desktop.click(if (pen && e.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY != 0) 2 else 1)
                        if (!again) { tapX = x0; tapY = y0 }
                        tapT = if (again) 0 else e.eventTime
                    }
                    Doing.Pressed -> Desktop.click(2)
                    Doing.Drag -> Desktop.button(1, false)
                    else -> {}
                }
                doing = Doing.Nothing
            }
            MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(long)
                if (doing == Doing.Drag) Desktop.button(1, false)
                doing = Doing.Nothing
            }
        }
        return true
    }

    private fun moved(e: MotionEvent, pad: Boolean, slop: Float) {
        if (e.pointerCount >= 2) {
            val x = (e.getX(0) + e.getX(1)) / 2
            val y = (e.getY(0) + e.getY(1)) / 2
            val s = hypot(e.getX(0) - e.getX(1), e.getY(0) - e.getY(1))
            if (doing == Doing.Two) {
                if (abs(s - span0) > 26 * dp) { doing = Doing.Zoom; span = s; xl = x; yl = y }
                else if (hypot(x - x0, y - y0) > 12 * dp) { doing = Doing.Scroll; if (!pad) aim(x0, y0); xl = x; yl = y }
            }
            if (doing == Doing.Zoom && span > 0) {
                val z = (zoom * s / span).coerceIn(1f, 8f)
                val k = z / zoom
                ox = x - (xl - ox) * k
                oy = y - (yl - oy) * k
                zoom = z
                place()
            }
            if (doing == Doing.Scroll) {
                // First what is hidden here, then the PC's own page.
                val (rx, ry) = pan(x - xl, y - yl)
                wx += rx; wy += ry
                val notch = 28 * dp
                val nx = (wx / notch).toInt(); val ny = (wy / notch).toInt()
                if (nx != 0 || ny != 0) {
                    wx -= nx * notch; wy -= ny * notch
                    if (abs(ny) >= abs(nx)) Desktop.wheel(0, ny) else Desktop.wheel(nx, 0)
                }
            }
            span = s; xl = x; yl = y
            return
        }
        val far = hypot(e.x - x0, e.y - y0) > slop
        when (doing) {
            Doing.Maybe, Doing.Pressed -> if (far) {
                removeCallbacks(long)
                if (pad) {
                    if (again || doing == Doing.Pressed) { Desktop.button(1, true); doing = Doing.Drag } else doing = Doing.Point
                    px = Desktop.pointer.x.toFloat(); py = Desktop.pointer.y.toFloat()
                } else {
                    aim(x0, y0)
                    Desktop.button(1, true)
                    doing = Doing.Drag
                    aim(e.x, e.y)
                }
                xl = e.x; yl = e.y
            }
            Doing.Drag, Doing.Point -> if (pad) {
                // Slow for a cell, quick across the screen.
                val d = hypot(e.x - xl, e.y - yl) / dp
                val k = (if (d < 3) 0.8f else if (d < 12) 1.3f else 2f) / scale
                px = (px + (e.x - xl) * k).coerceIn(world.left.toFloat(), world.right - 1f)
                py = (py + (e.y - yl) * k).coerceIn(world.top.toFloat(), world.bottom - 1f)
                xl = e.x; yl = e.y
                Desktop.move(px.roundToInt(), py.roundToInt())
                see()
                invalidate()
            } else aim(e.x, e.y)
            else -> {}
        }
    }

    // ---- a mouse, a touchpad, a pen in the air

    override fun onGenericMotionEvent(e: MotionEvent): Boolean {
        if (Desktop.at != Desktop.At.On || world.isEmpty || !e.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) return super.onGenericMotionEvent(e)
        val m = e.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE
        when (e.actionMasked) {
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> { mouse = true; aim(e.x, e.y) }
            MotionEvent.ACTION_SCROLL -> {
                wx += e.getAxisValue(MotionEvent.AXIS_HSCROLL); wy += e.getAxisValue(MotionEvent.AXIS_VSCROLL)
                val nx = wx.toInt(); val ny = wy.toInt()
                wx -= nx; wy -= ny
                if (ny != 0) Desktop.wheel(0, ny)
                if (nx != 0) Desktop.wheel(-nx, 0)
            }
            MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.ACTION_BUTTON_RELEASE -> if (m) {
                val b = when (e.actionButton) { MotionEvent.BUTTON_PRIMARY -> 1; MotionEvent.BUTTON_SECONDARY -> 2; MotionEvent.BUTTON_TERTIARY -> 4; else -> 0 }
                if (b != 0) { aim(e.x, e.y); Desktop.button(b, e.actionMasked == MotionEvent.ACTION_BUTTON_PRESS) }
            }
        }
        return true
    }

    /** The PC's own pointer is drawn instead. */
    override fun onResolvePointerIcon(e: MotionEvent, i: Int): PointerIcon = PointerIcon.getSystemIcon(context, if (Desktop.shape != null) PointerIcon.TYPE_NULL else PointerIcon.TYPE_ARROW)

    // ---- keys

    override fun onKeyDown(code: Int, e: KeyEvent) = key(e, true) || super.onKeyDown(code, e)
    override fun onKeyUp(code: Int, e: KeyEvent) = key(e, false) || super.onKeyUp(code, e)

    @Suppress("DEPRECATION")
    override fun onKeyMultiple(code: Int, n: Int, e: KeyEvent): Boolean {
        e.characters?.let { Desktop.type(it) }
        return true
    }

    private fun key(e: KeyEvent, down: Boolean): Boolean {
        // The right button of some mice comes as "back" too.
        if (e.keyCode == KeyEvent.KEYCODE_BACK) return e.isFromSource(InputDevice.SOURCE_MOUSE)
        if (Desktop.at != Desktop.At.On) return false
        val real = e.scanCode != 0
        Keys.of(e)?.let {
            if (real) Desktop.key(it, down, e) else if (down) Desktop.press(it)
            return true
        }
        if (real) return false
        val c = e.unicodeChar
        if (c == 0) return false
        if (down) Desktop.type(String(Character.toChars(c)))
        return true
    }

    /** Only while it's asked for: otherwise some tablets put their keyboard up by themselves. */
    override fun onCheckIsTextEditor() = Desktop.keys

    override fun onCreateInputConnection(a: EditorInfo): InputConnection? {
        if (!Desktop.keys) return null
        // Letters as they are typed, nothing guessed or corrected.
        a.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        a.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or EditorInfo.IME_ACTION_NONE
        return object : BaseInputConnection(this, false) {
            private var half = ""

            /** Some keyboards change a word while it is being written. */
            private fun word(now: String) {
                val same = half.commonPrefixWith(now).length
                repeat(half.codePointCount(same, half.length)) { Desktop.press(14) }
                if (now.length > same) Desktop.type(now.substring(same))
                half = now
            }

            override fun setComposingText(t: CharSequence, p: Int): Boolean { word(t.toString()); return true }
            override fun commitText(t: CharSequence, p: Int): Boolean { word(t.toString()); half = ""; return true }
            override fun finishComposingText(): Boolean { half = ""; return true }
            override fun deleteSurroundingText(b: Int, a: Int): Boolean {
                repeat(b.coerceAtMost(200)) { Desktop.press(14) }
                repeat(a.coerceAtMost(200)) { Desktop.press(111) }
                half = ""
                return true
            }
            override fun deleteSurroundingTextInCodePoints(b: Int, a: Int) = deleteSurroundingText(b, a)
            override fun performEditorAction(i: Int): Boolean { Desktop.press(28); return true }
        }
    }

    override fun onWindowFocusChanged(has: Boolean) {
        super.onWindowFocusChanged(has)
        if (has) Desktop.copied() else Desktop.letGo()
    }

    override fun onAttachedToWindow() { super.onAttachedToWindow(); Desktop.view = this; arrange(); requestFocus() }
    override fun onDetachedFromWindow() {
        removeCallbacks(long)
        if (Desktop.view === this) Desktop.view = null
        super.onDetachedFromWindow()
    }
}
