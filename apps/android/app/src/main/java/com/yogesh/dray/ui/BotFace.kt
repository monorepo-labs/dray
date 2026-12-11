package com.yogesh.dray.ui

import android.animation.ValueAnimator
import android.graphics.BlurMaskFilter
import android.os.Build
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.BotFaces
import com.yogesh.dray.model.BotFaces.Finish
import com.yogesh.dray.model.BotFaces.State
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.BotAvatar
import com.yogesh.dray.wire.face

/** Each body parsed once: a list draws dozens of faces on every redraw. */
private val bodies = HashMap<String, Pair<Path, Rect>>()

private fun body(shape: String) = bodies.getOrPut(shape) {
    val path = PathParser().parsePathString(BotFaces.paths.getValue(shape)).toPath()
    path to path.getBounds()
}

/**
 * The gradient body: SVG's `radialGradient` at cx 0.32, cy 0.22, r 0.95 in the body's own
 * bounding box, so an oblong body takes an oval gradient, as the desktop's does.
 */
private class GlossBrush(private val stops: List<Long>, private val box: Rect) : ShaderBrush() {
    override fun createShader(size: Size): Shader = android.graphics.RadialGradient(
        0f, 0f, 1f, stops.map { it.toInt() }.toIntArray(), floatArrayOf(0f, 0.55f, 1f), android.graphics.Shader.TileMode.CLAMP,
    ).apply {
        setLocalMatrix(android.graphics.Matrix().apply {
            setScale(0.95f * box.width, 0.95f * box.height)
            postTranslate(box.left + 0.32f * box.width, box.top + 0.22f * box.height)
        })
    }
}

/** Everything a face's look settles before it moves: its body, paints and eyes. */
private class Paints(avatar: BotAvatar, val finish: Finish) {
    val shape = BotFaces.shapeOf(avatar)
    val path: Path
    val eyes = BotFaces.eyes.getValue(shape)
    val white = BotFaces.colourOf(avatar)?.name == "white"
    val fill: Brush
    val rim = Color(BotFaces.rimColour(avatar)).copy(alpha = BotFaces.RIM_OPACITY)
    /** Light eyes are white shading down a little, top to bottom, in each eye's own box. */
    val lightEyes = finish == Finish.Gradient && BotFaces.lightEyes(avatar)
    val eyeInk = Color(if (finish == Finish.Gradient) BotFaces.GLOSS_DARK_EYE else BotFaces.FLAT_EYE)

    init {
        val (p, box) = body(shape)
        path = p
        fill = if (finish == Finish.Gradient) GlossBrush(BotFaces.glossStops(avatar), box) else SolidColor(Color(BotFaces.bodyColour(avatar)))
    }

    fun eyeBrush(top: Float, height: Float): Brush =
        if (lightEyes) Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.95f), Color.White.copy(alpha = 0.72f)), top, top + height)
        else SolidColor(eyeInk)
}

/** CSS `ease-in-out`, every keyframe's easing unless it names its own. */
private val easeInOut = CubicBezierEasing(0.42f, 0f, 0.58f, 1f)

private class Key(val at: Float, val value: Float, val ease: Easing = easeInOut)

/** A CSS keyframe track at `p`, 0 to 1: each segment eased by the easing of the keyframe it leaves. */
private fun track(p: Float, keys: Array<Key>): Float {
    for (i in 1 until keys.size) {
        val a = keys[i - 1]
        val b = keys[i]
        if (p <= b.at) {
            if (b.at <= a.at) return b.value
            return a.value + (b.value - a.value) * a.ease.transform((p - a.at) / (b.at - a.at))
        }
    }
    return keys.last().value
}

/** Where a looping animation of `duration` seconds is at `seconds`, 0 to 1. */
private fun phase(seconds: Float, duration: Double): Float = ((seconds / duration) % 1.0).toFloat().let { if (it < 0) it + 1 else it }

// BotFace.css's keyframes. Breath and glance take their reach from the face's motion.
private fun breathe(p: Float, to: Float) = track(p, arrayOf(Key(0f, 1f), Key(0.15f, 1f), Key(0.42f, to), Key(0.5f, to), Key(0.77f, 1f), Key(1f, 1f)))

private fun glance(p: Float, left: Float, right: Float) = track(
    p, arrayOf(Key(0f, 0f), Key(0.3f, 0f), Key(0.38f, left), Key(0.55f, left), Key(0.62f, right), Key(0.72f, right), Key(0.82f, 0f), Key(1f, 0f)),
)

/** Shut in about a seventh of a cycle, eased in and out: a pill, a dash, and back. */
private val blinkKeys = arrayOf(
    Key(0f, 1f, CubicBezierEasing(0.55f, 0f, 0.9f, 0.45f)), Key(0.4f, 1f, CubicBezierEasing(0.55f, 0f, 0.9f, 0.45f)),
    Key(0.455f, 0.12f), Key(0.47f, 0.12f, CubicBezierEasing(0.1f, 0.55f, 0.45f, 1f)), Key(0.545f, 1f), Key(1f, 1f),
)

/** A typing dot's rise and brightening, 1.2s a round. */
private val dotLift = arrayOf(Key(0f, 0f), Key(0.3f, -4f), Key(0.6f, 0f), Key(1f, 0f))
private val dotOpacity = arrayOf(Key(0f, 0.7f), Key(0.3f, 1f), Key(0.6f, 0.7f), Key(1f, 0.7f))

/**
 * A bot's face, or a bot task's: the desktop's `BotFace` (#2034), an upright body in one of ten
 * shapes with two upright pill eyes sized to it. A task wears the face its session id seeds.
 * `look` says what the bot is doing: idle is still, alive breathes, glances and blinks at its
 * pace, and working runs that at half the reach with its eyes turned into three typing dots.
 * `still` holds every face drawn by the dozen. Touch has no pointer, so the desktop's hover
 * follow and grow have no counterpart here.
 */
@Composable
fun BotFace(
    seed: String,
    avatar: BotAvatar? = null,
    size: Dp = 20.dp,
    modifier: Modifier = Modifier,
    look: BotFaces.Look = BotFaces.Look(State.Idle),
    still: Boolean = false,
    finish: Finish = BotFaces.finish,
) {
    val face = avatar ?: remember(seed) { BotFaces.seededAvatar(seed) }
    val paints = remember(face, finish) { Paints(face, finish) }
    val eyes = paints.eyes
    // The eyes squash and fade into the dots in 0.3s, and back when work ends.
    val work by animateFloatAsState(if (look.state == State.Working) 1f else 0f, tween(300, easing = easeInOut), label = "work")
    val moving = !still && look.state != State.Idle && ValueAnimator.areAnimatorsEnabled()
    val motion = remember(size, look) { BotFaces.motion(size.value <= BotFaces.ROW_SIZE, if (look.state == State.Working) null else look.pace) }
    // Faces side by side must not breathe and blink in step.
    val delay = remember(seed) { (BotFaces.hashSeed(seed) % 5000) / 1000f }
    val clock = remember { mutableFloatStateOf(0f) }
    LaunchedEffect(moving) {
        if (!moving) return@LaunchedEffect
        val start = withFrameNanos { it }
        while (true) withFrameNanos { clock.floatValue = (it - start) / 1e9f }
    }
    Canvas(modifier.size(size)) {
        val k = this.size.width / 100f
        // Read here, not above, so a frame redraws the face without recomposing it.
        val t = if (moving) clock.floatValue else 0f
        val cycle = phase(t + delay, motion.cycle)
        val grow = if (moving) breathe(cycle, motion.breathe) else 1f
        val shift = if (moving) glance(cycle, motion.left, motion.right) else 0f
        val blink = if (moving) track(phase(t + delay, motion.blink), blinkKeys) else 1f
        scale(k, k, pivot = Offset.Zero) {
            scale(grow, grow, pivot = Offset(50f, 50f)) {
                drawBody(paints)
                translate(left = shift) {
                    val top = eyes.centre - eyes.height / 2
                    for ((i, x) in listOf(50 - eyes.gap / 2 - eyes.width, 50 + eyes.gap / 2).withIndex()) {
                        if (work >= 1f) continue
                        val centre = Offset(x + eyes.width / 2, eyes.centre)
                        withTransform({
                            translate(left = (if (i == 0) -2.2f else 2.2f) * work)
                            scale(1f, (1 - 0.54f * work) * blink, pivot = centre)
                        }) {
                            drawRoundRect(
                                paints.eyeBrush(top, eyes.height), Offset(x, top), Size(eyes.width, eyes.height),
                                CornerRadius(eyes.width / 2), alpha = 1 - work,
                            )
                        }
                    }
                    if (work > 0f) drawDots(paints, work, if (moving) t else null)
                }
            }
        }
    }
}

@Composable
fun BotFace(bot: Bot, size: Dp = 20.dp, modifier: Modifier = Modifier, look: BotFaces.Look = BotFaces.Look(State.Idle), still: Boolean = false) =
    BotFace(bot.id, bot.face, size, modifier, look, still)

/** The body, and on the gradient its soft glow inside the edge. Flat white gets a hairline, or it melts into a white sheet. */
private fun DrawScope.drawBody(paints: Paints) {
    if (paints.finish == Finish.Flat && paints.white) drawPath(paints.path, Color.Black.copy(alpha = 0.14f), style = Stroke(2f))
    drawPath(paints.path, paints.fill)
    // A blur mask is dropped by the hardware renderer before Android 9, which would leave a hard
    // line inside the edge, so those draw the gradient alone.
    if (paints.finish != Finish.Gradient || Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return
    clipPath(paints.path) {
        drawIntoCanvas { canvas ->
            val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                style = android.graphics.Paint.Style.STROKE
                strokeWidth = 9f
                color = paints.rim.toArgb()
                // SVG's stdDeviation 3, in the face's own units: Android turns a radius r into sigma 0.57735r + 0.5.
                maskFilter = BlurMaskFilter((3f - 0.5f) / 0.57735f, BlurMaskFilter.Blur.NORMAL)
            }
            canvas.nativeCanvas.drawPath(paints.path.asAndroidPath(), paint)
        }
    }
}

/**
 * The eyes as a typing indicator: three dots in their place, a little wider than an eye, the outer
 * two a little past where the eyes were, rising one after another while the face moves.
 */
private fun DrawScope.drawDots(paints: Paints, work: Float, seconds: Float?) {
    val eyes = paints.eyes
    val r = eyes.width * 0.54f
    val step = (eyes.gap + eyes.width) / 2 + 3 * (eyes.width / 12)
    val grow = 0.6f + 0.4f * work
    scale(grow, grow, pivot = Offset(50f, eyes.centre)) {
        for (i in -1..1) {
            val p = seconds?.let { phase(it - (i + 1) * 0.15f, 1.2) }
            val lift = p?.let { track(it, dotLift) } ?: 0f
            val alpha = p?.let { track(it, dotOpacity) } ?: 1f
            val cy = eyes.centre + lift
            drawCircle(paints.eyeBrush(cy - r, 2 * r), r, Offset(50 + i * step, cy), alpha = work * alpha)
        }
    }
}
