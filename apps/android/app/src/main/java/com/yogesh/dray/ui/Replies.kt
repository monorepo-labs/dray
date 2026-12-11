package com.yogesh.dray.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.offset
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.previewLine
import com.yogesh.dray.wire.ReplyRef
import kotlinx.coroutines.delay
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.IntOffset
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

// Replies (#1937), the desktop's Replies.tsx: the composer's quote strip, the quote in a sent
// bubble, and the jump back to the original with its border for a moment.

/** How long a jumped-to message keeps its border before it fades. */
private const val LIT_MS = 1000L

private val triangle = PathParser().parsePathString(
    "M43.53 22.74Q49.7 12.53 55.69 22.84L76.05 57.89Q82.04 68.2 69.88 68.1L28.56 67.76Q16.4 67.66 22.57 57.45L43.53 22.74Z",
).toPath()
private val hook = PathParser().parsePathString("M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3").toPath()
private val dot = PathParser().parsePathString("M12 17h.01").toPath()

/**
 * An open question's face: the bot avatars' triangle with a question mark in it, since a question
 * has no asker to draw. Drawn 1.18 times its box, as the desktop's `QuestionGlyph`, so it sits in a
 * face's slot at a face's weight.
 */
@Composable
fun QuestionGlyph(size: Dp, modifier: Modifier = Modifier) {
    Canvas(modifier.size(size)) {
        val k = this.size.width / 100f * 1.18f
        translate(this.size.width / 2 - 50 * k, this.size.height / 2 - 50 * k) {
            scale(k, k, pivot = Offset.Zero) {
                translate(0f, 8f) { drawPath(triangle, Dray.text.copy(alpha = 0.8f)) }
                translate(30.3f, 36.8f) {
                    scale(1.6f, 1.6f, pivot = Offset.Zero) {
                        val line = Stroke(2.75f, cap = StrokeCap.Round, join = StrokeJoin.Round)
                        drawPath(hook, Dray.page, style = line)
                        drawPath(dot, Dray.page, style = line)
                    }
                }
            }
        }
    }
}

/** What a reply points at, drawn small ahead of its text: the triangle for a question, the task's face for a task. */
@Composable
private fun ReplyMark(reply: ReplyRef, size: Dp) {
    when {
        reply.questionId != null -> QuestionGlyph(size)
        reply.taskId != null -> BotFace(reply.taskId, size = size)
    }
}

/** The composer's strip while it replies: what to, and × to stop replying. */
@Composable
fun ReplyStrip(reply: ReplyRef, cancel: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(bottom = 10.dp).height(36.dp).clip(RoundedCornerShape(Dray.Radius.md)).background(Dray.card)
            .padding(start = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(Icons.AutoMirrored.Filled.Reply, null, Modifier.size(14.dp), tint = Dray.tertiary)
        ReplyMark(reply, 18.dp)
        Text(
            previewLine(reply.text), Modifier.weight(1f, fill = reply.need == null), style = Dray.Font.footnote.copy(color = Dray.text.copy(alpha = 0.75f)),
            maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        reply.need?.let {
            Text(it, Modifier.weight(1f), style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(
            Modifier.size(36.dp).clip(CircleShape).clickable(onClick = cancel).semantics { contentDescription = "Stop replying" },
            contentAlignment = Alignment.Center,
        ) { Icon(Icons.Filled.Close, null, Modifier.size(14.dp), tint = Dray.tertiary) }
    }
}

/** The quote at the top of a sent reply's bubble; a tap jumps to the original where the chat holds one. */
@Composable
fun ReplyQuote(reply: ReplyRef) {
    val jump = LocalJump.current
    val to = reply.eventId?.takeIf { jump != null }
    Row(
        Modifier.fillMaxWidth().padding(bottom = 6.dp).clip(RoundedCornerShape(Dray.Radius.sm)).background(Color.White.copy(alpha = 0.14f))
            .then(if (to != null) Modifier.clickable(onClickLabel = "Show message") { jump?.go(to) } else Modifier)
            .padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        ReplyMark(reply, 16.dp)
        Text(previewLine(reply.text), style = Dray.Font.footnote.copy(color = Dray.onSent.copy(alpha = 0.85f)), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * A chat's jump to a message a quote names: [go] asks for it, the screen scrolls it into view, and
 * [lit] borders it for a moment. Provided by the screen, which knows its own list.
 */
class Jump {
    var lit by mutableStateOf<String?>(null)
        internal set
    internal var pending by mutableStateOf<String?>(null)
    /** Counts taps, so the same quote tapped again looks again. */
    internal var asked by mutableStateOf(0)
    fun go(eventId: String) { pending = eventId; asked++ }
}

val LocalJump = staticCompositionLocalOf<Jump?> { null }

/** What a chat does with a reply: put it in its composer. Null where nothing can be sent, a settled chat. */
val LocalReply = staticCompositionLocalOf<((ReplyRef) -> Unit)?> { null }

/**
 * Runs `jump` on `list`: the row holding the message (`rowOf`, its index in the list) is scrolled to,
 * and the message brings itself the rest of the way as it is lit. One above what is held is read back
 * a page at a time through `older`, which answers false once there is nothing left to read.
 */
@Composable
fun RunJump(jump: Jump, list: LazyListState, held: Any?, rowOf: (String) -> Int?, older: () -> Boolean) {
    var pages by remember { mutableStateOf(0) }
    // The scroll and the border run here, apart from the lookup: `held` moves on every event of a
    // live turn, and restarting with it cancelled a jump mid-scroll or left its border on for good.
    val scope = rememberCoroutineScope()
    LaunchedEffect(jump.asked, held) {
        val id = jump.pending ?: return@LaunchedEffect
        // The list's rows are noted as it lays out, which a page just read has not yet.
        withFrameNanos { }
        val index = rowOf(id)
        if (index == null) {
            // Read back a while for it, never without end.
            if (pages < 20 && older()) pages++ else { jump.pending = null; pages = 0 }
            return@LaunchedEffect
        }
        jump.pending = null
        pages = 0
        scope.launch { show(jump, list, id, index) }
    }
}

/** Scrolls to row `index` and borders message `id` for a moment, clearing the border however it ends. */
private suspend fun show(jump: Jump, list: LazyListState, id: String, index: Int) {
    try {
        list.animateScrollToItem(index, -list.layoutInfo.viewportSize.height / 3)
        jump.lit = id
        delay(LIT_MS)
    } finally {
        if (jump.lit == id) jump.lit = null
    }
}

/**
 * Borders a message while a quote's jump has it lit, without moving anything: drawn `outsetX`,
 * `outsetY` past its own bounds at `radius`. On at once, faded off, and brought fully into view.
 */
fun Modifier.ringWhenLit(eventId: String?, radius: Dp, outsetX: Dp = 0.dp, outsetY: Dp = 0.dp): Modifier = composed {
    val jump = LocalJump.current
    val lit = eventId != null && jump?.lit == eventId
    val color by animateColorAsState(
        if (lit) Dray.text.copy(alpha = 0.32f) else Dray.text.copy(alpha = 0f),
        tween(if (lit) 0 else 500), label = "ring",
    )
    val requester = remember { BringIntoViewRequester() }
    LaunchedEffect(lit) { if (lit) runCatching { requester.bringIntoView() } }
    bringIntoViewRequester(requester).drawWithContent {
        drawContent()
        if (color.alpha > 0f) {
            val x = outsetX.toPx(); val y = outsetY.toPx(); val r = radius.toPx()
            drawRoundRect(
                color, Offset(-x, -y), Size(size.width + 2 * x, size.height + 2 * y), CornerRadius(r, r), style = Stroke(1.5.dp.toPx()),
            )
        }
    }
}

/** A chat list's rows in the order they were added, so a jump can find one's index by its key. */
class RowOrder {
    private val keys = ArrayList<Any>()
    fun start() = keys.clear()
    fun add(key: Any) { keys += key }
    fun indexOf(key: Any): Int? = keys.indexOf(key).takeIf { it >= 0 }
}

/** `item`, noted in `order`. */
fun LazyListScope.row(order: RowOrder, key: Any, content: @Composable LazyItemScope.() -> Unit) {
    order.add(key)
    item(key, content = content)
}

/** A filled pill with an icon and its label: a card's own action, as the reply sheet's Open task. */
@Composable
fun CardPill(label: String, icon: androidx.compose.ui.graphics.vector.ImageVector, onClick: () -> Unit) {
    Row(
        Modifier.height(34.dp).clip(CircleShape).background(Dray.raised).clickable(onClick = onClick).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(icon, null, Modifier.size(14.dp), tint = Dray.secondary)
        Text(label, style = Dray.Font.pill.copy(color = Dray.secondary))
    }
}

/** How far a lit message's border sits outside the agent's text, which has no bubble of its own. */
val RING_X = 8.dp
val RING_Y = 4.dp

/**
 * Lets a clip applied after this reach `x`, `y` past the box's edges, with nothing laid out moved
 * or resized: what follows is measured that much larger and placed back by as much.
 */
fun Modifier.bleed(x: Dp, y: Dp): Modifier = layout { measurable, constraints ->
    val px = x.roundToPx()
    val py = y.roundToPx()
    val placeable = measurable.measure(constraints.offset(2 * px, 2 * py))
    layout(placeable.width - 2 * px, placeable.height - 2 * py) { placeable.place(-px, -py) }
}

/** How far the finger travels before letting go replies. */
internal val SWIPE_REPLY = 64.dp

/** The reply icon's circle, and the room it leaves between itself and the row it is revealed beside. */
private val REPLY_ICON = 32.dp
private val REPLY_GAP = 4.dp

/**
 * A messenger's swipe to reply, the phone's one way to: `content` follows the finger right, the
 * reply icon fades in behind it, a light tick marks the threshold, and letting go past it runs
 * `onReply`. Only a horizontal drag is taken, so the list still scrolls and a code block still
 * pans. Plain where `onReply` is null, a settled chat. `iconStart` sets the icon in by a row's own
 * inset, so in a card it sits where the row's face rests rather than on the card's border.
 *
 * The row slides only as far as the icon needs, to [REPLY_GAP] past its edge, and stops there: the
 * finger's [SWIPE_REPLY] is geared down onto that, so the threshold still takes a deliberate drag.
 * Sliding by the finger's own distance left a wide empty gap between the icon and the row.
 */
@Composable
fun SwipeToReply(onReply: (() -> Unit)?, modifier: Modifier = Modifier, iconStart: Dp = 0.dp, content: @Composable () -> Unit) {
    if (onReply == null) return Box(modifier) { content() }
    val haptic = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val shift = remember { Animatable(0f) }
    val reply by rememberUpdatedState(onReply)
    // `iconStart` is the row's inset too, so the row's ink begins there and the reach is the same everywhere.
    val reach = with(LocalDensity.current) { (REPLY_ICON + REPLY_GAP).toPx() }
    val gear = reach / with(LocalDensity.current) { SWIPE_REPLY.toPx() }
    var armed by remember { mutableStateOf(false) }
    fun settle() = scope.launch { shift.animateTo(0f, spring(stiffness = Spring.StiffnessMediumLow)) }
    Box(
        modifier.pointerInput(Unit) {
            detectHorizontalDragGestures(
                onDragEnd = {
                    if (armed) reply()
                    armed = false
                    settle()
                },
                onDragCancel = { armed = false; settle() },
            ) { change, dx ->
                change.consume()
                val next = (shift.value + dx * gear).coerceIn(0f, reach)
                scope.launch { shift.snapTo(next) }
                val past = next >= reach
                if (past && !armed) haptic.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                armed = past
            }
        },
    ) {
        val progress = (shift.value / reach).coerceIn(0f, 1f)
        Box(
            Modifier.align(Alignment.CenterStart).padding(start = iconStart).size(REPLY_ICON).graphicsLayer {
                alpha = progress
                scaleX = 0.6f + 0.4f * progress
                scaleY = 0.6f + 0.4f * progress
            }.clip(CircleShape).background(if (armed) Dray.raised else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) { Icon(Icons.AutoMirrored.Filled.Reply, null, Modifier.size(18.dp), tint = Dray.secondary) }
        Box(Modifier.offset { IntOffset(shift.value.roundToInt(), 0) }) { content() }
    }
}
