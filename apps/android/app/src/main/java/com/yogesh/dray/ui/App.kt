package com.yogesh.dray.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import com.yogesh.dray.store.OpenIntoBot
import com.yogesh.dray.store.allBots
import com.yogesh.dray.store.botChat
import kotlinx.coroutines.delay
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.runtime.rememberCoroutineScope
import android.animation.ValueAnimator
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.PairLink
import com.yogesh.dray.store.NewTask
import com.yogesh.dray.store.Store
import com.yogesh.dray.push.Presence
import com.yogesh.dray.push.Push

/** Where the app is: the list at the bottom of a stack, everything else pushed over it. */
sealed interface Route {
    data object List : Route
    data class Session(val key: SessionKey) : Route
    data class Changes(val key: SessionKey) : Route
    data class Add(val link: PairLink? = null, val scan: Boolean = false, val nonce: Long = System.nanoTime()) : Route
    data object Settings : Route
    /** A bot with no chat yet: its greeting, and the first message that starts one. */
    data class BotStart(val server: String, val botId: String) : Route
    /** Settings opened on one server's page, as a banner's Fix does. */
    data class ServerSettings(val id: String) : Route
    data object Notifications : Route
    data object Dictation : Route
    data object Pulls : Route
    data class Pull(val target: PullTarget) : Route
    data object Issues : Route
    data class Issue(val server: String, val id: String, val identifier: String) : Route
    data class NewIssue(val server: String, val place: String? = null) : Route
    data object Trackers : Route

    /** A route as strings, for the saved state a rotation restores the stack from. */
    fun save(): kotlin.collections.List<String> = when (this) {
        List -> listOf("list")
        is Session -> listOf("session", key.server, key.id)
        is Changes -> listOf("changes", key.server, key.id)
        // The link's token is already in Add server's own saved fields; this restores the same screen over them.
        is Add -> listOf("add", scan.toString(), nonce.toString(), link?.url.orEmpty(), link?.token.orEmpty(), link?.name.orEmpty())
        Settings -> listOf("settings")
        is BotStart -> listOf("bot-start", server, botId)
        is ServerSettings -> listOf("server-settings", id)
        Notifications -> listOf("notifications")
        Dictation -> listOf("dictation")
        Pulls -> listOf("pulls")
        is Pull -> with(target) { listOf("pull", server, key, repo, number.toString(), url, branch) }
        Issues -> listOf("issues")
        is Issue -> listOf("issue", server, id, identifier)
        is NewIssue -> listOf("new-issue", server, place.orEmpty())
        Trackers -> listOf("trackers")
    }

    companion object {
        fun restore(s: kotlin.collections.List<String>): Route? = when (s.firstOrNull()) {
            "list" -> List
            "session" -> Session(SessionKey(s[1], s[2]))
            "changes" -> Changes(SessionKey(s[1], s[2]))
            "add" -> Add(s[3].takeIf { it.isNotEmpty() }?.let { PairLink(it, s[4], s[5].ifEmpty { null }) }, s[1].toBoolean(), s[2].toLong())
            "settings" -> Settings
            "bot-start" -> BotStart(s[1], s[2])
            "server-settings" -> ServerSettings(s[1])
            "notifications" -> Notifications
            "dictation" -> Dictation
            "pulls" -> Pulls
            "pull" -> Pull(PullTarget(s[1], s[2], s[3], s[4].toInt(), s[5], s[6]))
            "issues" -> Issues
            "issue" -> Issue(s[1], s[2], s[3])
            "new-issue" -> NewIssue(s[1], s[2].ifEmpty { null })
            "trackers" -> Trackers
            else -> null
        }

        /** The stack through a rotation or a process the system reclaimed: the reader comes back where they were. */
        val stackSaver = listSaver<SnapshotStateList<Route>, ArrayList<String>>(
            save = { stack -> stack.map { ArrayList(it.save()) } },
            restore = { saved -> mutableStateListOf<Route>().apply { addAll(saved.mapNotNull { restore(it) }.ifEmpty { listOf(List) }) } },
        )
    }
}

/** The app's one navigation stack. A pairing link from outside pushes Add server, filled in. */
@Composable
fun App(incoming: PairLink?, consumed: () -> Unit) {
    val store = LocalStore.current
    // "Open bot at launch" puts the bot under the first frame, so the list never shows before it.
    // Only a fresh launch builds this; a restored one keeps the stack the reader left.
    val stack = rememberSaveable(saver = Route.stackSaver) {
        mutableStateListOf<Route>(Route.List).apply {
            if (incoming == null && Push.opening == null && !store.trays.shared) launchRoute(store)?.let(::add)
        }
    }
    val forward = remember { mutableStateOf(true) }
    // A card the switcher grew to full screen is already where the chat is, so its route lands with no slide.
    val instant = remember { mutableStateOf(false) }
    fun push(r: Route) { forward.value = true; instant.value = false; stack.add(r) }
    fun pop() { if (stack.size > 1) { forward.value = false; instant.value = false; stack.removeAt(stack.lastIndex) } }

    LaunchedEffect(incoming) {
        if (incoming != null) {
            // A link replaces whatever add screen is up rather than stacking a second.
            stack.removeAll { it is Route.Add }
            push(Route.Add(incoming))
            consumed()
        }
    }
    BackHandler(stack.size > 1) { pop() }
    // A tapped alert opens its chat over the list, wherever the reader was.
    LaunchedEffect(Push.opening) {
        val key = Push.opening ?: return@LaunchedEffect
        Push.opening = null
        stack.removeAll { it != Route.List }
        // Tagged with a copy through a Mac held back since, or the reverse (#1404).
        push(Route.Session(SessionKey(store.shownAs(key.server), key.id)))
    }
    LaunchedEffect(stack.last()) {
        Push.viewing = (stack.last() as? Route.Session)?.key
        Presence.show(Push.viewing)
    }
    // With no cached list to open from (a first launch), the bot opens once its server answers instead.
    // Anything that leaves the list first — an alert, a link, the reader's own tap — spends it, as does a slow server.
    var launchSpent by rememberSaveable { mutableStateOf(stack.size > 1) }
    LaunchedEffect(stack.size) { if (stack.size > 1) launchSpent = true }
    LaunchedEffect(Unit) { delay(10_000); launchSpent = true }
    // The share menu's files wait on New Task, which is the foot of the list.
    LaunchedEffect(store.trays.shared) {
        if (!store.trays.shared) return@LaunchedEffect
        launchSpent = true
        stack.removeAll { it != Route.List }
    }
    val late = if (!launchSpent && store.live.isNotEmpty() && store.live.all { store.known(it.id) }) launchRoute(store) else null
    LaunchedEffect(late) {
        val route = late ?: return@LaunchedEffect
        launchSpent = true
        push(route)
    }
    NotificationAsk()
    val holder = rememberSaveableStateHolder()
    val context = LocalContext.current
    val task = remember { NewTask(store, context.applicationContext) }
    val scope = rememberCoroutineScope()
    // The chat the switcher was entered from while it is up, and that chat as it looked then.
    var switching by remember { mutableStateOf<SessionKey?>(null) }
    var shot by remember { mutableStateOf<ImageBitmap?>(null) }
    val screen = rememberGraphicsLayer()
    // Read once: the peek has played or the switcher was used, and the chat as it looked while the peek plays.
    var learned by remember { mutableStateOf(SwitcherLearned.learned(context)) }
    var peekShot by remember { mutableStateOf<ImageBitmap?>(null) }
    fun learn() {
        learned = true
        SwitcherLearned.learn(context)
    }
    val haptics = LocalHapticFeedback.current
    val enterSwitcher = { key: SessionKey ->
        // On entering alone, as the edge swipe takes; leaving plays none.
        if (switching == null) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
        if (switching == null) scope.launch {
            learn()
            peekShot = null
            shot = runCatching { screen.toImageBitmap() }.getOrNull()
            switching = key
        }
        Unit
    }
    // Once ever, a chat that has others to switch to slides left to show the next card's edge, then springs back.
    // It waits for the chat to settle first, and plays for nobody who has used the switcher or turned animations off.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(stack.last()) {
        // A picture of the chat left behind must not play over wherever the reader went.
        peekShot = null
        val key = (stack.last() as? Route.Session)?.key ?: return@LaunchedEffect
        if (learned || !ValueAnimator.areAnimatorsEnabled()) return@LaunchedEffect
        delay(1000)
        if (learned || switching != null || !lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) return@LaunchedEffect
        if (!store.switches(key) || store.switcherKeys(store.chatOf(key)).size < 2) return@LaunchedEffect
        val now = runCatching { screen.toImageBitmap() }.getOrNull() ?: return@LaunchedEffect
        learn()
        peekShot = now
    }

    CompositionLocalProvider(LocalNewTask provides task, LocalOpenSession provides { push(Route.Session(it)) }, LocalEnterSwitcher provides enterSwitcher) { Box(Modifier.fillMaxSize()) {
        AnimatedContent(
            stack.last(),
            Modifier.drawWithContent {
                screen.record { this@drawWithContent.drawContent() }
                drawLayer(screen)
            },
            transitionSpec = {
                if (instant.value) EnterTransition.None togetherWith ExitTransition.None
                else if (forward.value) (slideInHorizontally { it / 4 } + fadeIn()) togetherWith (slideOutHorizontally { -it / 8 } + fadeOut())
                else (slideInHorizontally { -it / 8 } + fadeIn()) togetherWith (slideOutHorizontally { it / 4 } + fadeOut())
            },
            label = "route",
        ) { route ->
            // Kept per route, so the list comes back scrolled and filtered as it was left.
            holder.SaveableStateProvider(route.toString()) { when (route) {
                Route.List -> ListScreen(
                    openSession = { push(Route.Session(it)) },
                    openSettings = { push(it?.let(Route::ServerSettings) ?: Route.Settings) },
                    addServer = { push(Route.Add(scan = it)) },
                    startBot = { server, bot -> push(Route.BotStart(server, bot)) },
                    openPulls = { push(Route.Pulls) },
                    openIssues = { push(Route.Issues) },
                )
                is Route.Session -> {
                    val bot = store.bot(route.key)
                    if (bot != null) BotChatScreen(route.key, bot, ::pop, openTask = { push(Route.Session(it)) },
                        openSession = { push(Route.Session(it)) }) { push(Route.ServerSettings(it)) }
                    else TranscriptScreen(
                        route.key, ::pop, openChanges = { push(Route.Changes(route.key)) }, openSession = { push(Route.Session(it)) },
                    ) { push(Route.ServerSettings(it)) }
                }
                is Route.Changes -> ChangesScreen(route.key, ::pop)
                is Route.BotStart -> store.bots[route.server]?.firstOrNull { it.id == route.botId }?.let { bot ->
                    BotStartScreen(route.server, bot, ::pop) { key ->
                        stack.removeAt(stack.lastIndex)
                        push(Route.Session(key))
                    }
                } ?: LaunchedEffect(Unit) { pop() }
                is Route.Add -> AddServerScreen(route.link, route.scan, ::pop)
                Route.Settings -> SettingsScreen(null, ::pop, { push(Route.Dictation) }, { push(Route.Notifications) }) { push(Route.Add(scan = true)) }
                is Route.ServerSettings -> SettingsScreen(route.id, ::pop, { push(Route.Dictation) }, { push(Route.Notifications) }) { push(Route.Add(scan = true)) }
                Route.Notifications -> NotificationSettings(::pop)
                Route.Dictation -> DictationSettings(::pop)
                Route.Pulls -> PullsScreen(::pop) { row ->
                    push(Route.Pull(PullTarget(row.server, row.key, row.repoName, row.mark.number, row.id, row.mark.headRefName)))
                }
                is Route.Pull -> PullDetailScreen(route.target, ::pop) { push(Route.Session(it)) }
                Route.Issues -> IssuesScreen(::pop, addTracker = { push(Route.Trackers) }, newIssue = { server, place -> push(Route.NewIssue(server, place)) }) { server, issue ->
                    push(Route.Issue(server, issue.id, issue.identifier))
                }
                // One added from the Issues page is what it shows next.
                Route.Trackers -> TrackerSettings(::pop) { store.issues.picks.pickTracker(it); pop() }
                is Route.NewIssue -> NewIssueScreen(route.server, route.place, ::pop) { made ->
                    stack.removeAt(stack.lastIndex)
                    push(Route.Issue(route.server, made.id, made.identifier))
                }
                is Route.Issue -> IssueDetailScreen(route.server, route.id, route.identifier, ::pop) { push(Route.Session(it)) }
            } }
        }
        switching?.let { from ->
            val keys = remember(from) { store.switcherKeys(from) }
            SwitcherView(from, keys, shot) { picked ->
                if (picked != null) {
                    instant.value = true
                    // The bot under a task opened over it pops back to; anything else opens on its own, over the list.
                    val under = stack.indexOfLast { it is Route.Session && store.chatOf(it.key) == picked }
                    if (under >= 0) while (stack.size > under + 1) stack.removeAt(stack.lastIndex)
                    else {
                        while (stack.size > 1) stack.removeAt(stack.lastIndex)
                        stack.add(Route.Session(picked))
                    }
                }
                switching = null
                shot = null
            }
        }
        peekShot?.let { SwitcherPeek(it) { peekShot = null } }
        Box(Modifier.align(Alignment.TopCenter).statusBarsPadding()) { ErrorToast() }
    } }
}

/**
 * Where "Open bot at launch" goes, read off the store as it stands: the picked bot's chat, or its
 * start screen where it has none yet. The cached list answers this before any socket is up.
 */
private fun launchRoute(store: Store): Route? {
    if (!OpenIntoBot.on) return null
    val (server, bot) = OpenIntoBot.target(store.allBots) ?: return null
    return store.botChat(server, bot).lastOrNull()?.let { Route.Session(it) } ?: Route.BotStart(server, bot.id)
}
