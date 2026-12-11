package com.yogesh.dray.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PageSize
import androidx.compose.foundation.pager.PagerDefaults
import androidx.compose.foundation.pager.PagerSnapDistance
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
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
import kotlin.math.abs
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
 * The app switcher for chats: the open one shrinks into a card among the others, swiped through
 * sideways, a slow drag one card and a fling several. Cards are laid out at full screen size and
 * the whole strip scaled, so the open card starts as the screen itself and no card moves in the
 * strip as it grows or shrinks. `shot` is the open chat as it looked, and only its card shows a
 * picture; `done` gets the picked chat, or null to stay on `from`.
 */
@Composable
fun SwitcherView(from: SessionKey, keys: List<SessionKey>, shot: ImageBitmap?, done: (SessionKey?) -> Unit) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState(keys.indexOf(from).coerceAtLeast(0)) { keys.size }
    val scale = remember { Animatable(1f) }
    var shrunk by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf(false) }
    // How far into the switcher it is, 0 full screen to 1 shrunk; a spring's overshoot runs past 1.
    val inward = (1f - scale.value) / (1f - SCALE)

    LaunchedEffect(Unit) {
        haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        shrunk = true
        // iOS's spring(duration: 0.38, bounce: 0.12): stiffness (2π/0.38)², damping 1 - bounce.
        scale.animateTo(SCALE, spring(dampingRatio = 0.88f, stiffness = 273f))
    }

    /** Centres the card if it isn't, then grows it back to the screen and opens it. */
    fun pick(k: SessionKey) {
        if (!shrunk || leaving) return
        leaving = true
        scope.launch {
            val i = keys.indexOf(k)
            if (pager.currentPage != i || pager.currentPageOffsetFraction != 0f) pager.animateScrollToPage(i, animationSpec = tween(220, easing = FastOutSlowInEasing))
            scale.animateTo(1f, spring(dampingRatio = 1f, stiffness = 385f))
            done(if (k == from) null else k)
        }
    }
    BackHandler { pick(from) }

    BoxWithConstraints(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = inward.coerceIn(0f, 1f))).pointerInput(Unit) {},
        contentAlignment = Alignment.Center,
    ) {
        val wide = maxWidth / SCALE
        HorizontalPager(
            pager,
            Modifier.requiredWidth(wide).fillMaxSize().graphicsLayer { scaleX = scale.value; scaleY = scale.value },
            contentPadding = PaddingValues(horizontal = (wide - maxWidth) / 2),
            pageSize = PageSize.Fixed(maxWidth),
            pageSpacing = maxWidth * 0.06f,
            beyondViewportPageCount = 1,
            flingBehavior = PagerDefaults.flingBehavior(pager, pagerSnapDistance = PagerSnapDistance.atMost(keys.size)),
            userScrollEnabled = shrunk && !leaving,
            key = { keys[it].toString() },
        ) { i ->
            val k = keys[i]
            Box(
                Modifier.fillMaxSize()
                    .clip(RoundedCornerShape((26f / SCALE * inward.coerceAtLeast(0f)).dp))
                    // A tap that barely moved, never a flick the pager missed: on a busy frame a fast swipe's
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
