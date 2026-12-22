package com.yogesh.dray.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.switcherOrder
import com.yogesh.dray.store.Store
import com.yogesh.dray.store.allBots
import com.yogesh.dray.store.botChat
import android.content.Context
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// iOS's Switcher.swift.

/** Enters the switcher from the chat a right-edge swipe was made in; null where there is no switcher. */
val LocalEnterSwitcher = staticCompositionLocalOf<((SessionKey) -> Unit)?> { null }

/** The switcher's cards: what the list shows, bots' chats then its task rows, any other chat leading. */
fun Store.switcherKeys(from: SessionKey): List<SessionKey> =
    switcherOrder(allBots.mapNotNull { (server, bot) -> botChat(server, bot).lastOrNull() }, runs(null).flatMap { r -> r.rows.map { it.key } }, from)

/** The chat a session belongs to: a bot's newest session for any of its chat's, the session itself otherwise. */
fun Store.chatOf(key: SessionKey): SessionKey = bot(key)?.let { botChat(key.server, it).lastOrNull() } ?: key

/** How far in from the right edge a swipe into the switcher must start. */
private val EDGE = 24.dp
/** Android honours at most 200dp of gesture exclusion per edge; this band takes the swipe from system Back. */
private val EXCLUDED = 200.dp

/**
 * A swipe in from this chat's right edge enters the switcher. Read on the way down, so a touch that
 * is not one reaches the chat untouched, and taken whole once it is. Under gesture navigation the
 * system's Back owns the edge outside a 200dp band in the middle, the most Android lets an app keep.
 */
@Composable
fun Modifier.switcherEdge(key: SessionKey): Modifier {
    val enter = LocalEnterSwitcher.current ?: return this
    val go by rememberUpdatedState { enter(key) }
    val density = LocalDensity.current
    val edge = with(density) { EDGE.toPx() }
    val band = with(density) { EXCLUDED.toPx() }
    return this
        .systemGestureExclusion { c ->
            val mid = c.size.height / 2f
            Rect(c.size.width - edge, mid - band / 2, c.size.width.toFloat(), mid + band / 2)
        }
        .pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                if (down.position.x < size.width - edge) return@awaitEachGesture
                var dx = 0f
                var dy = 0f
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: return@awaitEachGesture
                    if (!change.pressed) return@awaitEachGesture
                    val d = change.positionChange()
                    dx += d.x
                    dy += d.y
                    if (abs(dy) > viewConfiguration.touchSlop && abs(dy) > abs(dx)) return@awaitEachGesture
                    if (-dx > viewConfiguration.touchSlop) break
                }
                go()
                // The rest of the swipe is the switcher's, never a scroll or a reply under it.
                do {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    event.changes.forEach { it.consume() }
                } while (event.changes.any { it.pressed })
            }
        }
}

/** Cards are drawn at this much of the screen. */
private const val SCALE = 0.76f

/**
 * The switcher strip's drag, in dp: how a released drag maps to cards, and how the strip follows the
 * finger. Pure, so it is unit-tested; iOS's `Switcher.steps`, `follow` and `band` (#2110).
 */
object SwitcherDrag {
    /** Release speed, in dp a second, a swipe must pass before it skips a card, and each further card's worth. */
    const val SKIP_SPEED = 1600f
    const val SPEED_PER_CARD = 800f

    /**
     * How many cards a released drag moves, signed, positive being on to the next card (a drag left).
     * An ordinary swipe moves one; distance past half a card's travel and speed past [SKIP_SPEED] each add more.
     * A drag pulled back at release stays put, as does one too short and slow to mean anything.
     */
    fun steps(translation: Float, velocity: Float, pitch: Float): Int {
        val along = -translation
        val speed = -velocity
        val nudge = pitch * 0.25f
        val flick = 300f
        if (abs(along) < nudge && abs(speed) < flick) return 0
        val dir = when {
            abs(along) < nudge -> if (speed > 0) 1 else -1
            along * speed < 0 && abs(speed) >= flick -> return 0
            else -> if (along > 0) 1 else -1
        }
        val far = max(0f, along * dir) / (pitch * 0.5f)
        val fast = max(0f, speed * dir - SKIP_SPEED) / SPEED_PER_CARD
        return dir * max(1, (far + fast).toInt())
    }

    /** Where the strip sits for a finger this far along: slow to start, then with it, `ramp / 2` behind. */
    fun follow(t: Float, ramp: Float = 56f): Float {
        val a = abs(t)
        val out = if (a < ramp) a * a / (2 * ramp) else a - ramp / 2
        return if (t < 0) -out else out
    }

    /** A scroll view's rubber band past an end: gives less the further it is pulled, never past `span`. */
    fun band(x: Float, span: Float): Float {
        val out = (1 - 1 / (abs(x) * 0.55f / span + 1)) * span
        return if (x < 0) -out else out
    }
}

/** How near the screen's left edge a drag starts to read as leaving the switcher, as iOS's `Switcher.edge`. */
private val LEAVE_EDGE = 24.dp
/** How far right a drag from that edge must go to leave. */
private val LEAVE_DISTANCE = 30.dp

/**
 * The app switcher for chats: the open one shrinks into a card among the others, dragged through
 * sideways. Cards are laid out at full screen size and the whole strip scaled, so the open card
 * starts as the screen itself and no card moves in the strip as it grows or shrinks. Its own drag
 * rather than a pager's, so an ordinary swipe moves one card, the strip eases in under the finger
 * and settles on a spring (#2117). `shot` is the open chat as it looked, and only its card shows a
 * picture; `done` gets the picked chat, or null to stay on `from`.
 */
@Composable
fun SwitcherView(from: SessionKey, keys: List<SessionKey>, shot: ImageBitmap?, done: (SessionKey?) -> Unit) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    val scale = remember { Animatable(1f) }
    var shrunk by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    // The centred card, and how far a finger or a settle has the strip off it, in screen px.
    var index by remember { mutableIntStateOf(keys.indexOf(from).coerceAtLeast(0)) }
    var offset by remember { mutableFloatStateOf(0f) }
    var settling by remember { mutableStateOf<Job?>(null) }
    // How far into the switcher it is, 0 full screen to 1 shrunk; a spring's overshoot runs past 1.
    val inward = (1f - scale.value) / (1f - SCALE)

    LaunchedEffect(Unit) {
        shrunk = true
        // iOS's spring(duration: 0.38, bounce: 0.12): stiffness (2π/0.38)², damping 1 - bounce.
        scale.animateTo(SCALE, spring(dampingRatio = 0.88f, stiffness = 273f))
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black.copy(alpha = inward.coerceIn(0f, 1f))), contentAlignment = Alignment.Center) {
        val density = LocalDensity.current.density
        val screen = maxWidth
        val width = constraints.maxWidth.toFloat()
        val gap = width * 0.06f
        // One card's travel on screen, the strip being scaled.
        val pitch = (width + gap) * SCALE

        /** Centres the card if it isn't, then grows it back to the screen and opens it. */
        fun pick(k: SessionKey) {
            if (!shrunk || leaving) return
            leaving = true
            settling?.cancel()
            scope.launch {
                val i = keys.indexOf(k)
                if (i != index || offset != 0f) {
                    offset += (i - index) * pitch
                    index = i
                    animate(offset, 0f, animationSpec = tween(220, easing = FastOutSlowInEasing)) { x, _ -> offset = x }
                }
                scale.animateTo(1f, spring(dampingRatio = 1f, stiffness = 385f))
                done(if (k == from) null else k)
            }
        }

        /**
         * Lands the strip on the card a released drag earns, carrying the finger's speed into the spring so
         * it decelerates on rather than starting from rest; a longer jump takes a little longer.
         */
        fun settle(translation: Float, velocity: Float) {
            val to = (index + SwitcherDrag.steps(translation / density, velocity / density, pitch / density)).coerceIn(0, keys.lastIndex)
            val moved = abs(to - index)
            // Rebased onto the card it lands on, so the strip doesn't jump this frame.
            offset += (to - index) * pitch
            index = to
            val left = -offset
            // Only speed toward the card counts, and no more than iOS's 12 lengths of what is left a second.
            val speed = if (abs(left) > 1 && velocity * left > 0) velocity.coerceIn(-12 * abs(left), 12 * abs(left)) else 0f
            // iOS's interpolatingSpring(duration:, bounce: 0.04): stiffness (2π/duration)², damping 1 - bounce.
            val duration = 0.42f + 0.06f * min(moved, 5)
            val stiffness = (2 * PI.toFloat() / duration).let { it * it }
            settling = scope.launch {
                animate(offset, 0f, speed, spring(dampingRatio = 0.96f, stiffness = stiffness)) { x, _ -> offset = x }
            }
        }
        BackHandler { pick(from) }

        val edge = LEAVE_EDGE.value * density
        Box(
            Modifier.fillMaxSize().pointerInput(keys, pitch) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    if (!shrunk || leaving) return@awaitEachGesture
                    // In from the left edge is leaving, never a drag back a card. Under gesture navigation the
                    // system's Back takes that edge before this sees more than a cancel; with buttons it lands here.
                    if (down.position.x <= edge) {
                        var last = down.position
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: return@awaitEachGesture
                            if (!change.pressed) break
                            last = change.position
                        }
                        if (last.x - down.position.x > LEAVE_DISTANCE.value * density) pick(from)
                        return@awaitEachGesture
                    }
                    // A grab mid-settle carries on from where the strip is.
                    settling?.cancel()
                    val start = offset
                    val tracker = VelocityTracker()
                    tracker.addPosition(down.uptimeMillis, down.position)
                    var t = 0f
                    fun follow(change: PointerInputChange) {
                        change.consume()
                        tracker.addPosition(change.uptimeMillis, change.position)
                        t = change.position.x - down.position.x
                        val raw = start + SwitcherDrag.follow(t / density) * density
                        // Past either end there is no card, so it gives as a scroll view's edge does.
                        val end = if (raw > 0) index == 0 else index == keys.lastIndex
                        offset = if (end) SwitcherDrag.band(raw, width) else raw
                    }
                    val slop = awaitHorizontalTouchSlopOrCancellation(down.id) { change, _ -> follow(change) }
                    // A cancel, the system taking the touch, lands back where it was rather than on a step.
                    val released = slop != null && horizontalDrag(slop.id) { follow(it) }
                    settle(if (released) t else 0f, if (released) tracker.calculateVelocity().x else 0f)
                }
            },
            contentAlignment = Alignment.Center,
        ) {
            // Wide enough that, scaled, it still covers the screen, so a tap on a neighbouring card lands.
            Box(
                Modifier.requiredWidth(screen / SCALE).fillMaxSize().graphicsLayer { scaleX = scale.value; scaleY = scale.value },
                contentAlignment = Alignment.Center,
            ) {
                // Every card is built, fine for tens of chats; draw only those near `index` if lists grow to hundreds.
                keys.forEachIndexed { i, k ->
                    key(k) {
                        Box(
                            Modifier.requiredWidth(screen).fillMaxSize()
                                .graphicsLayer { translationX = (i - index) * (width + gap) + offset / SCALE }
                                .clip(RoundedCornerShape((26f / SCALE * inward.coerceAtLeast(0f)).dp))
                                // A tap that barely moved, never the end of a drag: on a busy frame a fast swipe's
                                // moves can land with its lift, which `clickable` would take for a tap on this card.
                                .pointerInput(k) {
                                    awaitEachGesture {
                                        val down = awaitFirstDown()
                                        val up = waitForUpOrCancellation() ?: return@awaitEachGesture
                                        if ((up.position - down.position).getDistance() < viewConfiguration.touchSlop) pick(k)
                                    }
                                }
                                .semantics { role = Role.Button; onClick { pick(k); true } },
                        ) {
                            if (k == from && shot != null) Image(shot, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
                            else Placeholder(store, k)
                        }
                    }
                }
            }
        }
    }
}

/** Every card but the open chat's: its face over its name, in the middle. A bot's face is its own; a task's is made from its id, and dimmed. */
@Composable
private fun Placeholder(store: Store, k: SessionKey) {
    val bot = store.bot(k)
    Column(
        Modifier.fillMaxSize().background(Dray.page),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (bot != null) BotFace(bot, 88.dp) else BotFace(k.id, size = 88.dp, modifier = Modifier.alpha(0.1f))
        val title = bot?.name ?: store.items[k]?.title?.ifEmpty { null } ?: "Untitled"
        Text(
            title, Modifier.padding(horizontal = 28.dp),
            style = Dray.Font.title.copy(color = Color.White), maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
        )
    }
}

/** Whether a right-edge swipe in this chat enters the switcher: never in a bot's task, which the list hides. */
fun Store.switches(key: SessionKey): Boolean = items[key]?.hidden != true || bot(key) != null

/** Set once the peek has played or the switcher was entered, after which the peek never plays (iOS's `switcher.learned`). */
object SwitcherLearned {
    private fun prefs(context: Context) = context.getSharedPreferences("switcher", Context.MODE_PRIVATE)
    fun learned(context: Context) = prefs(context).getBoolean("learned", false)
    fun learn(context: Context) = prefs(context).edit().putBoolean("learned", true).apply()
}

/** How far the peek slides the chat, the gap before the next card and both cards' corners. */
private val PEEK_DISTANCE = 48.dp
private val PEEK_GAP = 12.dp
private val PEEK_RADIUS = 32.dp

/**
 * The open chat, as `shot` shows it, slid left onto black to show the next card's edge, then back;
 * `done` once home. A picture rather than the chat itself, so the bar and its buttons go with it,
 * as they do into the switcher. It takes no touches, so an edge swipe mid-peek still enters the switcher.
 */
@Composable
fun SwitcherPeek(shot: ImageBitmap, done: () -> Unit) {
    val offset = remember { Animatable(0f) }
    val density = LocalDensity.current
    LaunchedEffect(Unit) {
        // iOS's spring(duration: 0.4, bounce: 0) out and spring(duration: 0.5, bounce: 0) back: stiffness (2π/duration)².
        offset.animateTo(with(density) { -PEEK_DISTANCE.toPx() }, spring(dampingRatio = 1f, stiffness = 247f))
        delay(150)
        offset.animateTo(0f, spring(dampingRatio = 1f, stiffness = 158f))
        done()
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black)) {
        val gap = with(density) { (maxWidth + PEEK_GAP).toPx() }
        Image(
            shot, null,
            Modifier.fillMaxSize().graphicsLayer { translationX = offset.value }
                .clip(RoundedCornerShape(if (offset.value == 0f) 0.dp else PEEK_RADIUS)),
            contentScale = ContentScale.FillBounds,
        )
        Box(
            Modifier.fillMaxSize().graphicsLayer { translationX = gap + offset.value }
                .clip(RoundedCornerShape(PEEK_RADIUS)).background(Dray.card),
        )
    }
}
