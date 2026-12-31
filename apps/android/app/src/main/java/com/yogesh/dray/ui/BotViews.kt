package com.yogesh.dray.ui

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.automirrored.filled.Reply
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.WifiOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.yogesh.dray.store.overlaidItems
import com.yogesh.dray.model.BotItem
import com.yogesh.dray.model.PROMPT_LINES
import com.yogesh.dray.model.BotRow
import com.yogesh.dray.model.BotFaces
import com.yogesh.dray.model.BotVerdict
import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.Shot
import com.yogesh.dray.model.TaskLine
import com.yogesh.dray.model.chatTime
import com.yogesh.dray.model.lessonKind
import com.yogesh.dray.model.runKind
import com.yogesh.dray.model.plural
import com.yogesh.dray.model.prStatus
import com.yogesh.dray.model.previewLine
import com.yogesh.dray.model.runningLabel
import com.yogesh.dray.model.nestTasks
import com.yogesh.dray.model.taskLines
import com.yogesh.dray.model.treeParent
import com.yogesh.dray.model.verdictOf
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.Stall
import com.yogesh.dray.store.botChat
import com.yogesh.dray.store.botTasks
import com.yogesh.dray.store.ensureMarks
import com.yogesh.dray.store.hiddenAsks
import com.yogesh.dray.store.judgedStalls
import com.yogesh.dray.store.marksRead
import com.yogesh.dray.store.mergeTask
import com.yogesh.dray.store.stalls
import com.yogesh.dray.store.dismissQuestion
import com.yogesh.dray.store.TaskState
import com.yogesh.dray.store.task
import com.yogesh.dray.store.taskPr
import com.yogesh.dray.store.taskGroups
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.MergeCard
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.OpenQuestion
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.shortAge
import com.yogesh.dray.wire.slugKey
import com.yogesh.dray.wire.str
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.automirrored.outlined.Undo
import com.yogesh.dray.model.DiffRow
import com.yogesh.dray.model.unifiedDiff
import com.yogesh.dray.store.AutoMergeHint
import com.yogesh.dray.store.learnedDiff
import com.yogesh.dray.store.setBotAutoMerge
import com.yogesh.dray.store.undoLearned
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.ui.unit.DpOffset
import com.yogesh.dray.store.deleteBot
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// BotViews.swift, restated: the list's bot row, the bot chat's rows, merge cards, Waiting on you and the Tasks sheet.

/** A bot row's unread count: the desktop's dark `oklch(0.55 0.2 25)`, deeper so white reads on it. */
private val unread = Color(0xFFCC272E)

// The list's row

/**
 * A bot in the list, the desktop sidebar's inbox row: its face, its name over how long since it
 * last spoke, and one line of its newest reply. The face carries the state ([BotFaces.faceOf]):
 * typing-dot eyes while it works, alive while it waits on the reader or a reply sits unread, with
 * a yellow dot or the unread count beside it. A long press
 * opens the desktop row's menu: Edit and Delete bot.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun BotListRow(server: String, bot: Bot, chat: SessionKey?, onClick: () -> Unit) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val item = chat?.let { store.items[it] }
    // A task's card is drawn in this chat, so the bot waits on the reader too.
    val asking = (chat?.let { store.isAsking(it) } ?: false) || store.hiddenAsks(store.botTasks(store.botChat(server, bot))).isNotEmpty()
    val isUnread = item?.status == "completed"
    val preview = chat?.let { store.botState.previews[it] }
    Box {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp).clip(RoundedCornerShape(Dray.Radius.md))
                .combinedClickable(onClick = onClick, onLongClickLabel = "Bot actions", onLongClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    menu = true
                })
                .padding(start = 6.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box {
                BotFace(bot, 48.dp, look = BotFaces.faceOf(busy = chat != null && store.working(chat), asking = asking, unread = isUnread))
                Box(Modifier.align(Alignment.BottomEnd)) { Badge(asking, isUnread, preview?.replies ?: 0) }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        bot.name, Modifier.weight(1f),
                        style = Dray.Font.body.copy(fontWeight = if (isUnread) FontWeight.SemiBold else FontWeight.Normal),
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                    if (server in store.lost) Icon(Icons.Outlined.WifiOff, "Server offline", Modifier.size(14.dp), tint = Dray.tertiary)
                    else parseDate(item?.modified)?.let { Text(shortAge(it), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
                }
                // No line at all with nothing to say, so the name sits level with the face.
                // A server that words the line sends it plain; an older one sends the raw reply.
                val line = preview?.takeIf { it.plain }?.text
                    ?: previewLine(preview?.text ?: bot.greeting?.lastOrNull() ?: bot.welcome ?: "")
                if (line.isNotEmpty()) {
                    Text(line, style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 250.dp), offset = DpOffset(20.dp, 0.dp), containerColor = Dray.raised) {
            MenuAction("Edit…", Icons.Outlined.Edit) { menu = false; editing = true }
            HorizontalDivider(color = Dray.border)
            MenuAction("Delete bot…", Icons.Outlined.DeleteOutline, color = Dray.destructive) { menu = false; deleting = true }
        }
    }
    if (editing) BotSheet(editing = server to bot, close = { editing = false })
    if (deleting) DeleteBotConfirm(server, bot) { deleting = false }
}

/** The desktop's confirm, word for word: the server settles the bot's open chat itself. */
@Composable
private fun DeleteBotConfirm(server: String, bot: Bot, close: () -> Unit) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    AlertDialog(
        onDismissRequest = close,
        containerColor = Dray.card,
        title = { Text("Delete ${bot.name}?", style = Dray.Font.headline) },
        text = { Text("Its instructions and memory go with it, and its chat is settled.", style = Dray.Font.subhead.copy(color = Dray.secondary)) },
        confirmButton = {
            TextButton({
                close()
                // The store's scope: the row, and this dialog with it, leaves the list before the reply lands.
                store.scope.launch {
                    runCatching { store.deleteBot(server, bot) }.onFailure {
                        store.lastError = it.message
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    }
                }
            }) { Text("Delete", color = Dray.destructive) }
        },
        dismissButton = { TextButton(close) { Text("Cancel", color = Dray.secondary) } },
    )
}

/** Ringed in the page's colour, the desktop's cut-out hole. */
@Composable
private fun Badge(asking: Boolean, isUnread: Boolean, replies: Int) {
    if (asking) {
        Box(
            Modifier.offset(x = 1.dp).size(12.dp).clip(CircleShape).background(Dray.page).padding(2.dp).clip(CircleShape).background(Dray.accent)
                .semantics { contentDescription = "Waiting on you" },
        )
    } else if (isUnread) {
        Box(
            Modifier.offset(x = 2.dp, y = 1.dp).clip(CircleShape).background(Dray.page).padding(2.dp)
                .heightIn(min = 18.dp).widthIn(min = 18.dp).clip(CircleShape).background(unread)
                .semantics { contentDescription = if (replies == 1) "1 new reply" else "$replies new replies" },
            contentAlignment = Alignment.Center,
        ) {
            if (replies > 0) Text("$replies", Modifier.padding(horizontal = 5.dp), style = Dray.Font.footnoteStrong.copy(fontSize = 11.sp, lineHeight = 14.sp))
        }
    }
}

/** A bot's header: a bot's folder is no project, so its face and name as a chip, which opens the bot. */
@Composable
fun BotTitle(bot: Bot, modifier: Modifier = Modifier, edit: () -> Unit) {
    Row(
        modifier.widthIn(max = 240.dp).height(44.dp).clip(CircleShape).background(Dray.card).border(1.dp, Dray.hairline, CircleShape)
            .clickable(onClickLabel = "Edit bot", onClick = edit).padding(start = 6.dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        BotFace(bot, 32.dp)
        Text(bot.name, style = Dray.Font.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

// The chat

/** Before the first row, and before any row 15 minutes or more after the one above. */
fun timeLabel(rows: List<BotRow>, i: Int): String? {
    val at = parseDate(rows[i].ts) ?: return null
    if (i > 0) {
        val before = parseDate(rows[i - 1].ts)
        if (before != null && at - before < 15 * 60_000L) return null
    }
    return chatTime(at)
}

/** A card the reader has written three times past shrinks to its one line. */
fun lateCard(items: List<BotItem>, row: BotRow): Boolean {
    val card = (row as? BotRow.One)?.item as? BotItem.Card ?: return false
    val i = items.indexOfFirst { it.id == card.id }
    if (i < 0) return false
    return items.subList(i + 1, items.size).count { it is BotItem.User } >= 3
}

/**
 * What the reader has open in a bot's chat, held by the chat: a row scrolled away, or a lesson the
 * next one folds into a run, loses what it remembers itself.
 */
class BotFolds(val scope: CoroutineScope, opened: List<String> = emptyList(), read: List<String> = emptyList()) {
    /** Runs opened, by row id, and a lesson opened while alone. */
    var runs by mutableStateOf(opened.toSet())
        private set
    /** Every id a row was drawn under, for `botRows`. */
    val held = opened.toHashSet()
    private val lessons = HashMap<String, LessonFold>().apply { read.forEach { put(it, LessonFold(reopen = true)) } }
    /** Lessons whose change is on screen. */
    val read get() = lessons.filterValues { it.open || it.reopen }.keys.toList()

    fun set(id: String, open: Boolean) { runs = if (open) runs + id else runs - id }
    fun lesson(id: String) = lessons.getOrPut(id) { LessonFold() }
}

/**
 * One lesson's change: read once, open or not, and what came of an undo. `reopen`: it was open when
 * the chat was left, and its change, which is not saved, is still to be read again.
 */
class LessonFold(var reopen: Boolean = false) {
    var rows by mutableStateOf<List<DiffRow>?>(null)
    var open by mutableStateOf(false)
    var reading by mutableStateOf(false)
    var busy by mutableStateOf(false)
    var error by mutableStateOf<String?>(null)
}

/** Saved, so a task opened from a run comes back to the run still open, and to the change being read. */
@Composable
fun rememberBotFolds(chat: SessionKey, scope: CoroutineScope): BotFolds =
    rememberSaveable(chat, saver = listSaver({ listOf(ArrayList(it.runs), ArrayList(it.read)) }, { (runs, read) -> BotFolds(scope, runs, read) })) { BotFolds(scope) }

/** One row of a bot's chat with what goes above it: the NEW divider and a time label. */
@Composable
fun BotChatRow(key: SessionKey, rows: List<BotRow>, i: Int, items: List<BotItem>, newFrom: String?, folds: BotFolds, openTask: (SessionKey) -> Unit, openSession: (SessionKey) -> Unit, routines: BotRoutinesModel, openRoutine: (String) -> Unit) {
    val row = rows[i]
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(28.dp)) {
        if (row.id == newFrom) NewDivider()
        timeLabel(rows, i)?.let {
            Text(it, Modifier.fillMaxWidth().padding(top = 8.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary), textAlign = TextAlign.Center)
        }
        BotRowView(key, row, lateCard(items, row), folds, openTask, openSession, routines, openRoutine)
    }
}

/**
 * An agent's reply as a bot chat draws it: a card-filled bubble short of the trailing edge, the
 * reader's reaction on its bottom corner, beside what was read. `modifier` is the bubble's own.
 *
 * A reaction lands on a message already read, so it must move nothing: the badge sits out to the
 * side, in the room the bubble stops short of, and inside the bubble's own height, which one line
 * of text gives it. Hung under the bubble it needed padding to clear the next row, and the chat
 * jumped. It laps the bubble by its padding less the ring, so no text is under it.
 */
@Composable
fun ReplyBubble(text: String, reaction: String? = null, modifier: Modifier = Modifier, eventId: String? = null) {
    Box(Modifier.padding(end = 32.dp)) {
        Box(modifier.ringWhenLit(eventId, Dray.Radius.xl).clip(RoundedCornerShape(Dray.Radius.xl)).background(Dray.card).padding(horizontal = 12.dp, vertical = 10.dp)) {
            MarkdownText(text)
        }
        reaction?.let { Box(Modifier.align(Alignment.BottomEnd).hung(x = (-8).dp, y = (-40).dp)) { ReactionBadge(it, mine = true) } }
    }
}

/** Draws its content `x`, `y` from where it is put and takes no room there, so a badge landing resizes nothing. */
private fun Modifier.hung(x: Dp, y: Dp = 0.dp) = layout { measurable, _ ->
    val placeable = measurable.measure(Constraints())
    layout(0, 0) { placeable.placeRelative(x.roundToPx(), y.roundToPx()) }
}

/** Where the replies the reader has not seen begin, as a messenger marks it. */
@Composable
fun NewDivider() {
    Row(Modifier.fillMaxWidth().semantics { contentDescription = "New messages" }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.weight(1f).height(1.dp).background(Dray.border))
        Text("NEW", style = Dray.Font.footnote.copy(fontSize = 11.sp, letterSpacing = 0.3.sp, color = Dray.secondary))
        Box(Modifier.weight(1f).height(1.dp).background(Dray.border))
    }
}

/**
 * The reader's own words in a bot's chat: the sent bubble, the bot's reaction out to the side of
 * its top corner, where it lands without moving anything — see [ReplyBubble].
 */
@Composable
fun BotUserBubble(text: String, images: List<ImageRef> = emptyList(), reaction: String? = null, replyTo: ReplyRef? = null, eventId: String? = null, lines: Int = PROMPT_LINES) {
    Column(Modifier.fillMaxWidth().padding(start = 48.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        // A message of pictures alone has no bubble, so the badge sits on the first one's corner.
        if (images.isNotEmpty()) BoxWithConstraints {
            Thumbnails(images, end = true, sent = true)
            val wide = minOf(maxWidth, 72.dp * images.size + 4.dp * (images.size - 1))
            if (text.isEmpty()) reaction?.let { Box(Modifier.align(Alignment.TopEnd).hung(x = -wide - 32.dp)) { ReactionBadge(it) } }
        }
        if (text.isNotEmpty()) {
            Box {
                Column(
                    Modifier.ringWhenLit(eventId, Dray.Radius.xl).clip(RoundedCornerShape(Dray.Radius.xl)).background(Dray.sent)
                        .padding(horizontal = 14.dp, vertical = 10.dp).width(IntrinsicSize.Max),
                ) {
                    replyTo?.let { ReplyQuote(it) }
                    ClampedText(text, Dray.Font.body.copy(color = Dray.onSent), lines = lines)
                }
                reaction?.let { Box(Modifier.align(Alignment.TopStart).hung(x = (-32).dp)) { ReactionBadge(it) } }
            }
        } else if (images.isEmpty()) reaction?.let { ReactionBadge(it) }
    }
}

@Composable
private fun BotRowView(key: SessionKey, row: BotRow, late: Boolean, folds: BotFolds, openTask: (SessionKey) -> Unit, openSession: (SessionKey) -> Unit, routines: BotRoutinesModel, openRoutine: (String) -> Unit) {
    val store = LocalStore.current

    /**
     * The task by its index entry, or by a prefix of its id as `dray session send` takes one: on the
     * bot's server first, then on any server, since a task on another machine (`--machine`) is that
     * machine's, reached as a shared server or a paired one.
     */
    fun task(id: String): SessionKey? {
        val exact = SessionKey(key.server, id)
        if (store.items[exact] != null) return exact
        val prefix = id.lowercase()
        val hits = store.items.keys.filter { it.id.startsWith(prefix) }
        return hits.filter { it.server == key.server }.singleOrNull() ?: hits.singleOrNull()
    }

    @Composable
    fun line(verb: String, modifier: Modifier = Modifier, chip: @Composable () -> Unit) {
        Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(verb, style = Dray.Font.subhead.copy(color = Dray.tertiary))
            chip()
        }
    }

    /** `fallback` names a task gone from the index, as a settled one is. */
    @Composable
    fun taskChip(id: String, fallback: String? = null) {
        val found = task(id)
        val title = found?.let { store.items[it]?.title }?.ifEmpty { null } ?: fallback ?: "Task"
        Chip(found?.id ?: id, null, title, found?.let { { openTask(it) } })
    }

    @Composable
    fun botChip(id: String?, name: String) {
        val bots = store.bots[key.server].orEmpty()
        val named = bots.filter { it.name.equals(name, ignoreCase = true) }
        val bot = bots.firstOrNull { it.id == id } ?: bots.firstOrNull { it.id == name } ?: named.singleOrNull()
        val chat = bot?.let { store.botChat(key.server, it).lastOrNull() }
        Chip(bot?.id ?: id ?: name, bot, bot?.name ?: name, chat?.let { { openSession(it) } })
    }

    @Composable
    fun run(verb: String, head: @Composable () -> Unit, each: @Composable () -> Unit) {
        val open = row.id in folds.runs
        Column(Modifier.animateContentSize(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            line(verb, Modifier.clip(RoundedCornerShape(6.dp)).clickable(onClickLabel = if (open) "Hide" else "Show") { folds.set(row.id, !open) }) {
                head()
                Chevron(open)
            }
            if (open) Column(
                // The rail the opened list hangs on, as iOS draws it.
                Modifier.drawBehind { drawLine(Dray.border, Offset.Zero, Offset(0f, size.height), 1.dp.toPx()) }.padding(start = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) { each() }
        }
    }

    /** `ids` are tasks, each with the title to use where the index has none. */
    @Composable
    fun tasks(verb: String, alone: String, ids: List<Pair<String, String?>>) {
        val parties = ids.distinctBy { (id, _) -> task(id)?.id ?: id }
        parties.singleOrNull()?.let { (id, title) -> return line(alone) { taskChip(id, title) } }
        run(verb, head = {
            Row(horizontalArrangement = Arrangement.spacedBy((-8).dp)) {
                for ((id, _) in parties.take(3)) BotFace(task(id)?.id ?: id, size = 20.dp)
            }
            Text("${parties.size} tasks", style = Dray.Font.subhead)
        }) { for ((id, title) in parties) taskChip(id, title) }
    }

    when (row) {
        is BotRow.Talk -> tasks("Messaged", "Messaged", row.items.map { it.target to null })
        is BotRow.Started -> tasks("Started", "Started a new task", row.items.map { it.sessionId to it.title })
        is BotRow.Lessons -> run(runKind(row.items.map { it.lesson }), head = {
            Text(plural(row.items.size, "update"), style = Dray.Font.subhead)
        }) { for (item in row.items) key(item.id) { LearnedRow(SessionKey(key.server, item.sessionId), item, folds) } }
        is BotRow.Routine -> {
            val last = row.items.last()
            RoutineLine(last, row.items.size, open = { openRoutine(last.routineId) }.takeIf { routines.list.any { it.id == last.routineId } })
        }
        is BotRow.One -> when (val item = row.item) {
            is BotItem.User -> BotUserBubble(item.text, item.images, item.reaction, item.replyTo, item.id)
            // Passed back to the bot that asked, so not said to the reader: the row alone, the words
            // left to the other bot's chat (#2357).
            is BotItem.Assistant -> if (item.repliedTo.isNotEmpty()) Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                for (to in item.repliedTo) line("Replied to") { botChip(to.botId, to.title) }
            } else SwipeToReply(LocalReply.current?.let { r -> { r(ReplyRef(item.id, item.text)) } }) {
                Reactable(SessionKey(key.server, item.sessionId ?: key.id), item.id, item.reaction) {
                    ReplyBubble(item.text, item.reaction, it, item.id)
                }
            }
            is BotItem.Notice -> FailureRow(item.text)
            is BotItem.Card -> MergeCardView(key.server, item.card, late, openTask, owner = store.bot(key))
            is BotItem.Issues -> IssueCardView(key.server, item, settled = store.items[key]?.archived == true)
            is BotItem.Task -> line("Started a new task") { taskChip(item.sessionId, item.title) }
            is BotItem.BotMessage -> Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                line("Message from") { botChip(item.botId, item.title) }
                // Another bot's message, so desktop's one-line clamp.
                BotUserBubble(item.text, lines = 1)
            }
            is BotItem.BotSent -> line("Messaged") { botChip(item.botId, item.name) }
            is BotItem.Learned -> LearnedRow(SessionKey(key.server, item.sessionId), item, folds) {
                // The next lesson to land folds this one into a run, which has to open on what is being read.
                folds.set(row.id, it)
            }
            is BotItem.Secret -> SecretAnswerLine(item.answer, key.server)
            is BotItem.Sent, is BotItem.Routine -> {}
        }
    }
}

/** A routine's run that did not get through, and how many times in a row. `open` is null once the routine is gone. */
@Composable
private fun RoutineLine(item: BotItem.Routine, times: Int, open: (() -> Unit)?) {
    val words = Dray.Font.subhead.copy(color = Dray.tertiary)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        item.fate.before?.let { Text(it, style = words) }
        Box(Modifier.weight(1f, fill = false)) {
            Chip(item.name, open) { Icon(Icons.Outlined.Schedule, null, Modifier.size(18.dp), tint = Dray.secondary) }
        }
        listOfNotNull(item.fate.after, "×$times".takeIf { times > 1 }).takeIf { it.isNotEmpty() }?.let {
            Text(it.joinToString(" "), style = words, maxLines = 1)
        }
    }
}

/** A face and a name, inline in a line of the chat; a tap opens it where there is something to open. */
@Composable
internal fun Chip(seed: String, bot: Bot?, title: String, open: (() -> Unit)?, size: androidx.compose.ui.unit.Dp = 18.dp) =
    Chip(title, open) { if (bot != null) BotFace(bot, size) else BotFace(seed, size = size) }

@Composable
private fun Chip(title: String, open: (() -> Unit)?, mark: @Composable () -> Unit) {
    Row(
        Modifier.clip(RoundedCornerShape(6.dp)).clickable(enabled = open != null) { open?.invoke() },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        mark()
        Text(title, style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

// Merge card

/**
 * The chat's merge card: the task and its PR's state, with Merge once GitHub says it can land, or
 * Fix conflicts. One line once merged or long past.
 */
@Composable
fun MergeCardView(server: String, card: MergeCard, compact: Boolean, openTask: (SessionKey) -> Unit, owner: Bot? = null) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        MergeCardBody(server, card, compact, openTask)
        val pr = LocalStore.current.marks[com.yogesh.dray.model.ProjectKey(server, card.prPath)]?.values?.firstOrNull { it.number == card.number }
        if (pr?.state == "OPEN" && owner != null) AutoMergeStrip(server, owner)
    }
}

@Composable
private fun MergeCardBody(server: String, card: MergeCard, compact: Boolean, openTask: (SessionKey) -> Unit) {
    val store = LocalStore.current
    val uri = LocalUriHandler.current
    val pr = store.marks[com.yogesh.dray.model.ProjectKey(server, card.prPath)]?.values?.firstOrNull { it.number == card.number }
    val read = store.marksRead(server, card.prPath)
    // The task where the phone can reach it: the chat's server, or a shared machine's. Null where it is not shared.
    val task = if (card.machine == null) SessionKey(server, card.taskId)
    else store.servers.firstOrNull { it.via?.parent == server && (it.via.machine == card.machine || it.name == card.machine) }?.let { SessionKey(it.id, card.taskId) }
    val title = task?.let { store.items[it]?.title }?.ifEmpty { null } ?: card.title
    val verdict = pr?.let { verdictOf(it) }
    // Said, never enforced: merging over it is the reader's call.
    val work = if (pr?.state == "MERGED") null else task?.let { runningLabel(store.running(it)) }
    LaunchedEffect(card.prPath) { store.ensureMarks(server, card.prPath) }

    if (compact || pr?.state == "MERGED" || (read && pr == null)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            pr?.let { PrGlyph(it, 14.dp) }
            Text(
                if (pr?.state == "MERGED") "Merged #${card.number}" else "#${card.number}",
                Modifier.clickable { runCatching { uri.openUri(card.url) } }, style = Dray.Font.subhead.copy(color = Dray.secondary),
            )
            Text("·", style = Dray.Font.subhead.copy(color = Dray.tertiary))
            Box(Modifier.weight(1f, fill = false)) { Chip(card.taskId, null, title, task?.let { { openTask(it) } }, 16.dp) }
            work?.let {
                Orb(OrbKind.Background, 14.dp)
                Text(it, style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 1)
            }
            Spacer(Modifier.weight(1f))
            if (pr != null && verdict != null) MergeControl(server, card, pr, verdict, task)
        }
    } else {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.group)).background(Dray.card)
                .border(1.dp, Dray.hairline, RoundedCornerShape(Dray.Radius.group)).padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            BotFace(card.taskId, size = 28.dp)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    title, Modifier.clickable(enabled = task != null) { task?.let(openTask) },
                    style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    pr?.let { PrGlyph(it, 14.dp) }
                    Text("#${card.number}", Modifier.clickable { runCatching { uri.openUri(card.url) } }, style = Dray.Font.footnote.copy(color = Dray.secondary))
                    if (pr?.state == "OPEN" && pr.checksState == "RUNNING") ChecksSpinner(13.dp)
                    words(pr, verdict)?.let { (text, tone) -> Text(text, style = Dray.Font.footnote.copy(color = tone), maxLines = 1) }
                    work?.let {
                        Text("·", style = Dray.Font.footnote.copy(color = Dray.tertiary))
                        Orb(OrbKind.Background, 14.dp)
                        Text(it, style = Dray.Font.footnote.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            if (pr != null && verdict != null) MergeControl(server, card, pr, verdict, task)
        }
    }
}

/**
 * Under a merge card in a bot's chat, outside it: the bot's Auto merge switch and what it is for,
 * until the reader turns it on once or picks Don't show again. Read when drawn, so the card it was
 * turned on under keeps it and later cards do not. Absent where the bot's agent takes no such
 * permission (`autoMerge` null). The desktop's `AutoMergeHint`.
 */
@Composable
private fun AutoMergeStrip(server: String, bot: Bot) {
    val store = LocalStore.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var hidden by remember { mutableStateOf(AutoMergeHint.hidden(context)) }
    // Turned on here, so this strip stays to show it took.
    var here by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf(false) }
    val on = bot.autoMerge == true
    LaunchedEffect(on) { if (on) AutoMergeHint.hide(context) }
    if (bot.autoMerge == null || hidden || (on && !here)) return
    fun toggle(next: Boolean) {
        error = false
        if (next) { AutoMergeHint.hide(context); here = true }
        scope.launch { runCatching { store.setBotAutoMerge(server, bot, next) }.onFailure { error = true } }
    }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        PickSwitch(on, set = ::toggle)
        Text(
            when {
                error -> "Couldn't change Auto merge"
                on -> "Next time, 👍 finished work and your bot takes it from there"
                else -> "Let your bot merge work you've approved"
            },
            Modifier.weight(1f).clickable { toggle(!on) },
            style = Dray.Font.footnote.copy(color = if (error) Dray.destructive else Dray.secondary),
        )
        if (!here) Text(
            "Don't show again",
            Modifier.clip(CircleShape).clickable { AutoMergeHint.hide(context); hidden = true }.padding(horizontal = 8.dp, vertical = 6.dp),
            style = Dray.Font.footnote.copy(color = Dray.tertiary),
        )
    }
}

/**
 * What a turn taught the bot, one lesson a line: the kind in grey, then the summary. A tap opens the
 * change beneath (`bot_learned_diff`), and Undo lives only there, under it (`bot_undo_learned`),
 * which reverts that file or skill and tells the bot. The desktop's `LearnedLine`.
 */
@Composable
private fun LearnedRow(key: SessionKey, item: BotItem.Learned, folds: BotFolds, opened: (Boolean) -> Unit = {}) {
    val store = LocalStore.current
    val fold = folds.lesson(item.id)

    /** `asked`: by a tap, which is told why a read failed. */
    fun show(asked: Boolean) {
        if (fold.rows != null) { fold.open = true; return }
        if (fold.reading) return
        fold.reading = true
        fold.error = null
        folds.scope.launch {
            try {
                val d = store.learnedDiff(key, item.commit, item.lesson.path)
                fold.rows = withContext(Dispatchers.Default) { unifiedDiff(d.before, d.after) }
                fold.open = true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (asked) fold.error = e.message ?: "The change couldn't be read."
            } finally {
                fold.reading = false
            }
        }
    }

    fun toggle() {
        val open = !fold.open
        opened(open)
        if (open) show(asked = true) else fold.open = false
    }

    LaunchedEffect(fold) {
        if (!fold.reopen) return@LaunchedEffect
        fold.reopen = false
        show(asked = false)
    }

    Column(Modifier.fillMaxWidth().animateContentSize(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            Modifier.clip(RoundedCornerShape(6.dp)).clickable(onClickLabel = if (fold.open) "Hide change" else "Show change", onClick = ::toggle),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(lessonKind(item.lesson), style = Dray.Font.subhead.copy(color = Dray.tertiary))
            Text(
                item.lesson.summary, Modifier.weight(1f, fill = false), maxLines = if (fold.open) Int.MAX_VALUE else 1, overflow = TextOverflow.Ellipsis,
                style = Dray.Font.subhead.copy(
                    color = Dray.text.copy(alpha = if (item.undone) 0.5f else 0.8f),
                    textDecoration = if (item.undone) TextDecoration.LineThrough else null,
                ),
            )
            if (fold.reading) CircularProgressIndicator(Modifier.size(12.dp), color = Dray.tertiary, strokeWidth = 1.5.dp)
            else Chevron(fold.open)
        }
        val r = fold.rows
        if (fold.open && r != null) {
            LearnedDiff(item.lesson.path, r)
            if (item.undone) Text("Undone", style = Dray.Font.footnote.copy(color = Dray.tertiary))
            else Row(
                Modifier.clip(CircleShape).clickable(enabled = !fold.busy) {
                    fold.busy = true
                    fold.error = null
                    folds.scope.launch {
                        runCatching { store.undoLearned(key, item.commit, item.lesson.path) }
                            .onFailure { fold.error = it.message ?: "Couldn't undo it." }
                        fold.busy = false
                    }
                }.padding(horizontal = 6.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(Icons.AutoMirrored.Outlined.Undo, null, Modifier.size(16.dp), tint = if (fold.busy) Dray.tertiary else Dray.secondary)
                Text(if (fold.busy) "Undoing…" else "Undo", style = Dray.Font.footnote.copy(color = if (fold.busy) Dray.tertiary else Dray.secondary))
            }
        }
        fold.error?.let { Text(sentence(it), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
    }
}

/** A lesson's change as the Changes screen draws a file's, in a well: its path, then the unified diff. */
@Composable
private fun LearnedDiff(path: String, rows: List<DiffRow>) {
    val digits = remember(rows) { rows.maxOfOrNull { (it as? DiffRow.Line)?.number ?: 0 }?.toString()?.length ?: 1 }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).background(Dray.well).padding(vertical = 4.dp)) {
        Row(Modifier.padding(horizontal = Dray.Space.s, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(Dray.Space.s), verticalAlignment = Alignment.CenterVertically) {
            FileIcon(path)
            Text(path, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (rows.isEmpty()) Text("No line changes", Modifier.padding(horizontal = Dray.Space.s, vertical = 6.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))
        SelectionContainer { Column { for (row in rows) DiffLine(row, digits) } }
    }
}

private fun words(pr: PrMark?, verdict: BotVerdict?): Pair<String, Color>? {
    if (pr == null || verdict == null) return "Reading status…" to Dray.tertiary
    return when (verdict) {
        BotVerdict.Merged -> "Merged" to Dray.tertiary
        BotVerdict.Closed -> "Closed without merging" to Dray.tertiary
        BotVerdict.Unknown -> "Checking mergeability…" to Dray.accent
        BotVerdict.Behind -> "Behind base" to Dray.accent
        BotVerdict.Blocked -> "Blocked" to Dray.accent
        else -> null
    }
}

@Composable
private fun MergeControl(server: String, card: MergeCard, pr: PrMark, verdict: BotVerdict, task: SessionKey?) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    var asked by remember { mutableStateOf(false) }
    if (pr.state == "OPEN" && !pr.isDraft && verdict == BotVerdict.Ready) {
        MergeTaskButton(server, card.taskId, card.prPath, card.number, card.branch)
    } else if (pr.state == "OPEN" && verdict == BotVerdict.Conflict && task != null) {
        Text(
            if (asked) "Asked the task" else "Fix conflicts",
            Modifier.height(34.dp).clip(CircleShape).background(Dray.raised).clickable(enabled = !asked) {
                asked = true
                scope.launch {
                    if (!store.send(task, "PR #${card.number} has merge conflicts with its base branch. Fix them and push.")) asked = false
                }
            }.padding(horizontal = 14.dp, vertical = 7.dp),
            style = Dray.Font.pill,
        )
    }
}

private enum class MergeMethod(val label: String) { squash("Squash and merge"), merge("Create a merge commit"), rebase("Rebase and merge") }

private fun Context.botPrefs() = getSharedPreferences("bots", Context.MODE_PRIVATE)

/** Merge for a bot's task: the method kept, a confirm, then the task settled. */
@Composable
fun MergeTaskButton(server: String, taskId: String, cwd: String, number: Int, branch: String, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    var confirming by remember { mutableStateOf(false) }
    var merging by remember { mutableStateOf(false) }
    val kept = remember { MergeMethod.entries.firstOrNull { it.name == context.botPrefs().getString("mergeMethod", null) } ?: MergeMethod.squash }
    Text(
        if (merging) "Merging…" else "Merge",
        modifier.height(34.dp).clip(CircleShape).background(Dray.merge).clickable(enabled = !merging) { confirming = true }
            .padding(horizontal = 16.dp, vertical = 7.dp),
        style = Dray.Font.pill.copy(color = Color.White),
    )
    if (confirming) AlertDialog(
        onDismissRequest = { confirming = false },
        containerColor = Dray.card,
        title = { Text("${kept.label} #$number?", style = Dray.Font.headline) },
        text = {
            Column {
                Text("The task settles once it lands.", style = Dray.Font.subhead.copy(color = Dray.secondary))
                Spacer(Modifier.height(12.dp))
                // The kept method first, so a second merge is one tap.
                for (m in listOf(kept) + MergeMethod.entries.filter { it != kept }) Text(
                    m.label,
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).clickable {
                        confirming = false
                        merging = true
                        context.botPrefs().edit().putString("mergeMethod", m.name).apply()
                        scope.launch {
                            val ok = store.mergeTask(server, taskId, cwd, number, branch, m.name)
                            haptics.performHapticFeedback(if (ok) HapticFeedbackType.LongPress else HapticFeedbackType.TextHandleMove)
                            merging = false
                        }
                    }.padding(vertical = 12.dp, horizontal = 4.dp),
                    style = Dray.Font.body.copy(color = if (m == MergeMethod.squash) Dray.text else Dray.text),
                )
            }
        },
        confirmButton = {},
        dismissButton = { TextButton({ confirming = false }) { Text("Cancel", color = Dray.secondary) } },
    )
}

// Waiting on you

/** Rows drawn before "Show N more", which opens them all in a sheet, so a long card doesn't push the chat off screen. */
private const val STALL_ROWS_SHOWN = 2

/**
 * The card at the foot of a chat: its open questions (#1937), then, in a bot's chat, its tasks that
 * wait on the reader. A question opens in place, whole, with Reply and Dismiss. A task's tap opens
 * in a sheet what the bot said about it (`bot_task_reply`); with none, the tap opens the task. X
 * dismisses the questions for good and puts the tasks away until one moves and stalls again.
 * `reply` puts a question or a task in the chat's composer.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StalledCard(
    chat: SessionKey, botId: String?, tasks: List<SessionKey>, openTask: (SessionKey) -> Unit,
    questions: List<OpenQuestion> = emptyList(), reply: ((ReplyRef) -> Unit)? = null,
) {
    val store = LocalStore.current
    var opened by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var dismissed by remember { mutableStateOf(context.botPrefs().getString("dismissedStalls", "").orEmpty()) }
    var picked by remember { mutableStateOf<Pair<Stall, String>?>(null) }
    var reading by remember { mutableStateOf<String?>(null) }
    var all by remember { mutableStateOf(false) }
    // Stalls ripen with time alone, so the card looks again each minute.
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { delay(60_000); now = System.currentTimeMillis() } }
    // Tasks are hidden, so the list never reads their repos' marks, and a ready PR would sit here with no Merge.
    LaunchedEffect(tasks) {
        tasks.mapNotNull { k -> store.items[k]?.let { k.server to it.projectPath } }.toSet().forEach { (s, p) -> store.ensureMarks(s, p) }
    }

    fun visible(): List<Stall> {
        if (botId == null) return emptyList()
        val gone = dismissed.split("\n").toSet()
        val card = store.judgedStalls(chat.server, botId, tasks, now) ?: store.stalls(tasks, now)
        return card.filter { it.id !in gone }
    }

    /** Reads the bot's reply before deciding: a sheet for it, or the task where there is none or the read failed. */
    fun pick(s: Stall) {
        if (reading != null) return
        reading = s.id
        scope.launch {
            val text = runCatching {
                store.call(chat.server, "bot_task_reply", jsonOf("sessionId" to chat.id, "taskId" to s.task.id), timeoutMs = 8_000).str
            }.getOrNull()
            reading = null
            if (text != null) picked = s to text
            else if (!s.offline) { all = false; openTask(s.task) }
        }
    }

    val rows = visible()
    val count = questions.size + rows.size
    // A reply closes what it came from: the sheet over the composer, and the row it opened.
    val answer = reply?.let { r -> { ref: ReplyRef -> all = false; opened = null; r(ref) } }

    @Composable
    fun question(q: OpenQuestion) = QuestionRowView(chat.server, q, opened == q.id, { opened = if (opened == q.id) null else q.id }, answer)

    if (count > 0) {
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.lg)).border(1.dp, Dray.border, RoundedCornerShape(Dray.Radius.lg)).padding(4.dp)
                .animateContentSize(),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Row(Modifier.padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Waiting on you", style = Dray.Font.footnote.copy(color = Dray.secondary))
                if (count > 1) Text("$count", Modifier.padding(start = 6.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))
                Spacer(Modifier.weight(1f))
                Box(
                    Modifier.size(28.dp).clip(CircleShape).clickable {
                        // Capped, so years of dismissals never grow without end.
                        dismissed = (dismissed.split("\n").filter { it.isNotEmpty() } + rows.map { it.id }).takeLast(200).joinToString("\n")
                        context.botPrefs().edit().putString("dismissedStalls", dismissed).apply()
                        questions.forEach { store.dismissQuestion(chat.server, it) }
                    }.semantics { contentDescription = "Dismiss" },
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Filled.Close, null, Modifier.size(14.dp), tint = Dray.tertiary) }
            }
            // Questions first, then tasks, under the one cap.
            for (q in questions.take(STALL_ROWS_SHOWN)) question(q)
            for (s in rows.take((STALL_ROWS_SHOWN - questions.size).coerceAtLeast(0))) StallRowView(chat, s, reading == s.id, answer) { pick(s) }
            if (count > STALL_ROWS_SHOWN) Text(
                "Show ${count - STALL_ROWS_SHOWN} more",
                Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).clickable { all = true }.padding(vertical = 8.dp),
                style = Dray.Font.footnote.copy(color = Dray.secondary), textAlign = TextAlign.Center,
            )
        }
    }

    if (all) ModalBottomSheet({ all = false }, containerColor = Dray.page) {
        Column(Modifier.padding(horizontal = 8.dp).padding(bottom = 24.dp).verticalScroll(rememberScrollState())) {
            CountTitle("Waiting on you", count, Modifier.padding(start = 12.dp, bottom = 8.dp))
            for (q in questions) question(q)
            for (s in rows) StallRowView(chat, s, reading == s.id, answer) { pick(s) }
        }
    }
    picked?.let { (s, text) ->
        BotReplySheet(chat, s.task, s.item.title, text, s.item, close = { picked = null }) {
            picked = null
            all = false
            if (!s.offline) openTask(s.task)
        }
    }
}

/**
 * An open question as a row: the triangle in a face's place, the question clamped to two lines, and
 * its age. A tap opens it in place, whole, with the message it was asked in, Reply and Dismiss.
 */
@Composable
private fun QuestionRowView(server: String, q: OpenQuestion, open: Boolean, toggle: () -> Unit, reply: ((ReplyRef) -> Unit)?) {
    val store = LocalStore.current
    val context = q.context?.trim()?.takeIf { it.isNotEmpty() && it != q.text.trim() }
    SwipeToReply(reply?.let { r -> { r(ReplyRef(q.eventId, q.text, questionId = q.id)) } }, iconStart = 8.dp) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).background(if (open) Dray.card else Color.Transparent)) {
        Row(
            Modifier.fillMaxWidth().clickable(onClick = toggle).padding(horizontal = 8.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            QuestionGlyph(32.dp)
            Text(q.text, Modifier.weight(1f), style = Dray.Font.subhead, maxLines = if (open) Int.MAX_VALUE else 2, overflow = TextOverflow.Ellipsis)
            parseDate(q.askedAt)?.let { Text(shortAge(it), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
        }
        if (open) Column(Modifier.padding(start = 50.dp, end = 12.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            context?.let { MarkdownText(it, Dray.Font.subhead.copy(color = Dray.text.copy(alpha = 0.8f))) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                reply?.let { r -> CardPill("Reply", Icons.AutoMirrored.Filled.Reply) { r(ReplyRef(q.eventId, q.text, questionId = q.id)) } }
                CardPill("Dismiss", Icons.Filled.Close) { store.dismissQuestion(server, q) }
            }
        }
    }
    }
}

@Composable
private fun StallRowView(chat: SessionKey, s: Stall, reading: Boolean, reply: ((ReplyRef) -> Unit)?, onClick: () -> Unit) {
    val need = s.judged?.need ?: s.item.need?.let { n ->
        val at = parseDate(n.at)
        val moved = parseDate(s.item.modified)
        if (at != null && moved != null && at >= moved) n.text else null
    }
    // A swipe is the reply, as on a question; the bot is told which task it is about.
    SwipeToReply(reply?.let { r -> { r(ReplyRef(null, s.item.title.ifEmpty { "Untitled" }, taskId = s.task.id, need = need)) } }, iconStart = 8.dp) {
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        BotFace(
            s.task.id, size = 32.dp,
            look = BotFaces.faceOf(busy = LocalStore.current.working(s.task), asking = LocalStore.current.isAsking(s.task), unread = s.item.status == "completed"),
        )
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                // The title and its PR take every free width, so the title is cut only where the rest
                // needs the room; a spacer weighted beside it held the title to half the row.
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(s.item.title.ifEmpty { "Untitled" }, Modifier.weight(1f, fill = false), style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    s.pr?.let {
                        PrGlyph(it, 13.dp)
                        Text("#${it.number}", style = Dray.Font.footnote.copy(color = if (s.ready) Dray.add else Dray.secondary))
                    }
                }
                if (s.ready && s.pr != null) {
                    val repo = s.judged?.repo
                    when {
                        s.checking -> Text("Checking…", style = Dray.Font.footnote.copy(color = Dray.tertiary))
                        // Its machine is down or out of reach: the bot's server merges by repo.
                        s.offline && repo != null -> MergeTaskButton(chat.server, s.task.id, slugKey(repo), s.pr.number, s.pr.headRefName)
                        !s.offline -> MergeTaskButton(s.task.server, s.task.id, s.item.projectPath, s.pr.number, s.pr.headRefName)
                    }
                }
                when {
                    reading -> CircularProgressIndicator(Modifier.size(12.dp), color = Dray.tertiary, strokeWidth = 1.5.dp)
                    s.offline -> Icon(Icons.Outlined.WifiOff, "Offline · last known state", Modifier.size(13.dp), tint = Dray.tertiary)
                    else -> parseDate(s.item.modified)?.let { Text(shortAge(it), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
                }
            }
            if (need != null) Text(need, style = Dray.Font.subhead.copy(color = Dray.text.copy(alpha = 0.7f)))
            // A need may never come (bot asleep, nothing to add), so no skeleton waits on one.
            else if (!s.ready) Text("Waiting for your reply", style = Dray.Font.subhead.copy(color = Dray.secondary))
        }
    }
    }
}

/** A sheet's title with its count beside it, quieter, as the desktop's tab headers draw it. */
@Composable
fun CountTitle(title: String, count: Int, modifier: Modifier = Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = Dray.Font.headline)
        Text("$count", style = Dray.Font.headline.copy(color = Dray.tertiary))
    }
}

/** What the bot said about a Waiting on you task, the desktop's `BotReply` in a sheet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BotReplySheet(chat: SessionKey, task: SessionKey, title: String, text: String, row: SessionItem, close: () -> Unit, open: () -> Unit) {
    val store = LocalStore.current
    // A task on a machine this phone holds no row for still has its reply in the bot's log: the card's own copy stands in.
    val held = remember(task) { store.items[task] != null }
    val item = store.items[task] ?: row
    val pr = store.prMark(task, item)
    // A merge, or a held task going away, settles it: nothing left to read or open.
    val gone = (held && store.items[task] == null) || pr?.let { prStatus(it) } == "merged"
    LaunchedEffect(gone) { if (gone) close() }
    ModalBottomSheet(close, containerColor = Dray.page) {
        androidx.compose.runtime.CompositionLocalProvider(LocalImageServer provides chat.server) {
            Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 32.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(title.ifEmpty { "Untitled" }, Modifier.weight(1f), style = Dray.Font.headline)
                    if (held && pr != null && prStatus(pr) == "ready") MergeTaskButton(task.server, task.id, item.projectPath, pr.number, pr.headRefName)
                }
                ReplyBubble(text)
                Row(
                    Modifier.height(34.dp).clip(CircleShape).background(Dray.raised).clickable(onClick = open).padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text("Open task", style = Dray.Font.pill.copy(color = Dray.secondary))
                    Icon(Icons.AutoMirrored.Filled.OpenInNew, null, Modifier.size(13.dp), tint = Dray.secondary)
                }
            }
        }
    }
}

// Tasks

/**
 * A bot's tasks, which the list leaves out, grouped and labelled as the desktop Tasks tab does (#1889): pinned, then
 * waiting on the reader, a PR ready to merge, one about to be, idle, working, set-aside ones last
 * and faded. A tap opens one over the bot's chat.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BotTasksSheet(
    server: String, bot: Bot, tasks: List<SessionKey>,
    /** The bot's chat, newest session first, whose pictures and recordings list under the Library. */
    chat: List<SessionKey>,
    routines: BotRoutinesModel,
    /** The routine to open on, in place of the list. */
    routineId: String?,
    open: (SessionKey) -> Unit, openImages: (List<Shot>, Int) -> Unit, dismiss: () -> Unit,
) {
    val store = LocalStore.current
    LaunchedEffect(Unit) {
        tasks.mapNotNull { k -> store.items[k]?.let { k.server to it.projectPath } }.toSet().forEach { (s, p) -> store.ensureMarks(s, p) }
    }

    /** The state a task files under, the desktop's `rowState`: the PR wins over working, since merging is what the reader came for. */
    fun state(key: SessionKey, item: SessionItem): TaskState {
        if (store.isAsking(key)) return TaskState.Asking
        val pr = store.taskPr(key, item)
        if (pr != null && pr.state == "OPEN" && !pr.isDraft) {
            if (verdictOf(pr) == BotVerdict.Ready) return TaskState.Ready
            if (prStatus(pr) in setOf("checksRunning", "needsReview", "unknown")) return TaskState.Soon
        }
        if (store.working(key) || store.inBackground(key)) return TaskState.Busy
        return TaskState.Idle
    }

    val live = store.overlaidItems().values.filter { it.archived != true }.map { it.sessionId }.toSet()
    val held = tasks.mapNotNull { k -> store.task(k)?.let { k to it } }
    // Each listed task's subtasks sit under it rather than filing on their own.
    val nested = nestTasks(held, { it.first.id }, { treeParent(it.second, live) })
        .let { (top, kids) -> top to kids.mapValues { e -> e.value.map { it.first } } }
    val groups = taskGroups(nested.first, ::state)

    LaunchedEffect(routines) { routines.opened() }
    var openRoutine by rememberSaveable { mutableStateOf(routineId) }
    // Read again without it, the routine was deleted or its bot's server dropped it: back to the list.
    val routine = openRoutine?.let { id -> routines.list.firstOrNull { it.id == id } }
    LaunchedEffect(openRoutine, routine == null) { if (routine == null) openRoutine = null }

    val library = rememberBotLibrary(server, bot.id)
    var openEntry by rememberSaveable { mutableStateOf<String?>(null) }
    // By key off the live list, for the routine's reason: a doc the bot deleted falls back to the list.
    val entry = openEntry?.let { k -> library.entries.firstOrNull { it.key == k } }
    LaunchedEffect(openEntry, entry == null, library.library == null) { if (entry == null && library.library != null) openEntry = null }
    // A picture goes to the chat's own viewer, which the sheet would sit over.
    val opener = rememberLibraryOpener(server, view = { openEntry = it.key }, image = { dismiss(); openImages(listOf(it), 0) })

    val attachments = rememberBotAttachments(server, chat)
    var playing by rememberSaveable { mutableStateOf<String?>(null) }
    val video = playing?.let { id -> attachments.items.firstOrNull { it.id == id } }

    ModalBottomSheet(
        dismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = false), containerColor = Dray.card,
        // The details take Back for themselves, to step out to the list.
        properties = ModalBottomSheetProperties(shouldDismissOnBackPress = routine == null && entry == null && video == null),
    ) {
        BackHandler(routine != null || entry != null || video != null) { openRoutine = null; openEntry = null; playing = null }
        if (routine != null) {
            Column(Modifier.imePadding().padding(horizontal = 8.dp).padding(bottom = 24.dp).verticalScroll(rememberScrollState())) {
                RoutineDetails(routines, routine) { openRoutine = null }
            }
            return@ModalBottomSheet
        }
        if (entry != null) {
            // Not scrolled here: the view keeps its bar, and Save in it, in sight and scrolls its body.
            Column(Modifier.imePadding().padding(horizontal = 8.dp).padding(bottom = 24.dp)) {
                LibraryView(server, entry) { openEntry = null }
            }
            return@ModalBottomSheet
        }
        if (video != null) {
            Column(Modifier.padding(horizontal = 8.dp).padding(bottom = 24.dp)) { AttachmentVideo(server, video) { playing = null } }
            return@ModalBottomSheet
        }
        val scroll = rememberScrollState()
        val subRow = with(LocalDensity.current) { SUB_ROW.toPx() }
        Column(Modifier.padding(horizontal = 8.dp).padding(bottom = 24.dp).verticalScroll(scroll)) {
            // Set-aside tasks are listed but not counted, as the desktop's Tasks tab counts.
            CountTitle("Tasks", tasks.count { store.task(it)?.aside != true }, Modifier.padding(start = 12.dp, bottom = 12.dp))
            if (tasks.isEmpty()) Text(
                "Nothing handed off yet. Work this bot starts shows up here.",
                Modifier.fillMaxWidth().padding(vertical = 32.dp).wrapContentWidth().widthIn(max = 280.dp),
                style = Dray.Font.subhead.copy(color = Dray.secondary), textAlign = TextAlign.Center,
            )
            val unfolded = store.botState.unfolded
            fun lines(k: SessionKey, unfolded: Set<String>) =
                taskLines(k, nested.second, { it.id }, { it in unfolded }, { store.working(it) && !store.isAsking(it) })
            // A subtask follows its parent wherever the parent files, one step in, on rails.
            @Composable
            fun draw(k: SessionKey) {
                val lines = lines(k, unfolded)
                for (line in lines) when (line) {
                    is TaskLine.Task -> key(line.task) { TaskRow(server, line.task, line.depth, line.guides, line.opens) { dismiss(); open(line.task) } }
                    is TaskLine.Fold -> key("fold", line.parent) {
                        SubtasksFold(line) {
                            store.botState.unfolded = if (line.open) unfolded - line.parent else unfolded + line.parent
                            // The rows that go were above it: scrolled back by their height, it stays under the finger.
                            if (line.open) scroll.dispatchRawDelta((lines(k, unfolded - line.parent).size - lines.size) * subRow)
                        }
                    }
                }
            }
            // The desktop Tasks tab's break between groups, each under its label.
            groups.forEachIndexed { i, group ->
                if (i > 0) Spacer(Modifier.height(16.dp))
                group.state.label?.let { TaskGroupLabel(it, group.rows.size) }
                for (k in group.rows) draw(k)
            }
            // The desktop More tab's order: Library, attachments, routines.
            BotLibrary(library, opener::open)
            BotAttachments(attachments, openImages = { shots, at -> dismiss(); openImages(shots, at) }) { playing = it.id }
            BotRoutines(routines) { openRoutine = it.id }
        }
    }
}

/** A group's heading, the desktop's `GroupLabel` in the Pinned heading's style: its count beside it only at two or more. */
@Composable
private fun TaskGroupLabel(label: String, count: Int) {
    Row(Modifier.padding(start = 12.dp, bottom = 4.dp).semantics(mergeDescendants = true) { heading() }, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = Dray.Font.footnote.copy(color = Dray.secondary))
        if (count > 1) Text("$count", style = Dray.Font.footnote.copy(color = Dray.tertiary, fontFeatureSettings = "tnum"))
    }
}

/** A subtask's row, a step shorter than its task's. */
private val SUB_ROW = 40.dp

private fun subIndent(depth: Int) = Rails.x + Rails.step * (depth - 1) + Rails.elbow

/** "Show all 40", or "Show less" once they are, laid out as the last subtask, with the orb of one at work out of sight. */
@Composable
private fun SubtasksFold(fold: TaskLine.Fold, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(SUB_ROW)
            .lineageRails(fold.depth, fold.guides, opens = false, mid = SUB_ROW / 2, clear = 0.dp)
            .clip(RoundedCornerShape(Dray.Radius.md)).clickable(role = Role.Button, onClick = onClick)
            .padding(start = subIndent(fold.depth), end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (fold.working) Box(Modifier.size(22.dp), contentAlignment = Alignment.Center) { Orb(OrbKind.Working, label = "Working") }
        Text(if (fold.open) "Show less" else "Show all ${fold.total}", style = Dray.Font.body.copy(color = Dray.secondary), maxLines = 1)
    }
}

@Composable
private fun TaskRow(
    server: String, key: SessionKey,
    /** How far under a listed task this subtask sits; 0 for a task. */
    depth: Int,
    /** Per level above, whether that ancestor's line carries on below this row. The last is the parent's. */
    guides: List<Boolean>,
    /** Subtasks of its own follow it. */
    opens: Boolean,
    onClick: () -> Unit,
) {
    val store = LocalStore.current
    val item = store.task(key) ?: return
    val sub = depth > 0
    // A subtask waits on its parent, not the reader: it never draws as asking.
    val asking = !sub && store.isAsking(key)
    val pr = store.taskPr(key, item)
    val working = store.working(key) && !store.isAsking(key)
    val background = store.inBackground(key) && !asking
    // A subtask says only whether it is working, and keeps no room for the orb while it is not.
    val faced = !sub || working
    val height = if (sub) SUB_ROW else 48.dp
    Row(
        Modifier.fillMaxWidth().height(height)
            .lineageRails(depth, guides, opens, mid = height / 2, clear = if (faced) 13.dp else 8.dp)
            .alpha(if (item.aside == true) 0.3f else 1f).clip(RoundedCornerShape(Dray.Radius.md))
            .clickable(onClick = onClick)
            .padding(start = if (sub) subIndent(depth) else 12.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (faced) Box(Modifier.size(22.dp), contentAlignment = Alignment.Center) {
            when {
                working -> Orb(OrbKind.Working)
                background -> Orb(OrbKind.Background)
                else -> BotFace(key.id, size = 22.dp, look = BotFaces.faceOf(asking = asking, unread = item.status == "completed"))
            }
        }
        Text(
            item.title.ifEmpty { "Untitled" }, Modifier.weight(1f),
            style = Dray.Font.body.copy(color = if (asking) Dray.accent else Dray.text), maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        // Asked of the bot's server, not `key`: a machine paired directly and shared too can hand the shared copy of a task that runs right here.
        if (store.items[SessionKey(server, key.id)] == null) Icon(Icons.Outlined.Dns, "Runs on ${store.name(key.server)}", Modifier.size(12.dp), tint = Dray.secondary)
        pr?.let {
            if (it.state == "OPEN" && it.checksState == "RUNNING") ChecksSpinner(14.dp) else PrGlyph(it, 14.dp)
            Text("#${it.number}", style = Dray.Font.footnote.copy(color = Dray.secondary))
        }
    }
}

/** Whether the server the bot lives on is up, for screens that act on it. */
fun com.yogesh.dray.store.Store.up(server: String) = serverState[server] == ConnState.Connected
