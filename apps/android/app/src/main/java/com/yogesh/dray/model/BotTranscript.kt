package com.yogesh.dray.model

import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.IssueCard
import com.yogesh.dray.wire.Lesson
import com.yogesh.dray.wire.MergeCard
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.SecretAnswer
import com.yogesh.dray.wire.arr
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.str
import kotlinx.serialization.json.JsonElement
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

// BotTranscript.swift, restated: the desktop's `botItems` in `botTranscript.ts`. Keep the three in step.

/** Not a subagent's own event: the wire sends `subagent: null` on the main thread's, which decodes as `JsonNull`. */
private val AgentEvent.isMain: Boolean get() = subagent == null || subagent is kotlinx.serialization.json.JsonNull

/** One thing a bot's chat draws: the conversation, not the work. */
sealed interface BotItem {
    val id: String
    val ts: String?

    /** `reaction`: the bot's emoji on it, the newest where it reacted twice. */
    data class User(override val id: String, val text: String, val images: List<ImageRef>, val reaction: String?, override val ts: String?, val replyTo: ReplyRef? = null) : BotItem
    /** `reaction`: the reader's emoji on it. `repliedTo`: the bots whose `--ask` it answers, which Dray passes it back to. */
    data class Assistant(
        override val id: String, val text: String, override val ts: String?, val reaction: String? = null, val sessionId: String? = null,
        val repliedTo: List<AskingBot> = emptyList(),
    ) : BotItem
    /** A failed turn's sentence, or an error the harness raised. */
    data class Notice(override val id: String, val text: String, override val ts: String?) : BotItem
    data class Card(override val id: String, val card: MergeCard, override val ts: String?) : BotItem
    /** `started`: the card's issues the reader already handed to the agent. */
    data class Issues(override val id: String, val sessionId: String, val card: IssueCard, val started: Set<Int>, override val ts: String?) : BotItem
    /** "Started a new task", from the server's `task_started`, or in an older log a `dray session new` and the id it printed. */
    data class Task(override val id: String, val sessionId: String, val title: String?, override val ts: String?) : BotItem
    /** "Messaged", from a `dray session send`; consecutive ones fold into one row. */
    data class Sent(override val id: String, val target: String, override val ts: String?) : BotItem
    /** A message another bot sent this one. */
    data class BotMessage(override val id: String, val botId: String, val title: String, val text: String, override val ts: String?) : BotItem
    /** "Messaged" another bot, by the id `dray bot send` printed where it did. */
    data class BotSent(override val id: String, val name: String, val botId: String?, override val ts: String?) : BotItem
    /** `sessionId`: the session whose log holds it, where its undo is logged. */
    data class Learned(override val id: String, val sessionId: String, val lesson: Lesson, val commit: String, val undone: Boolean, override val ts: String?) : BotItem
    /** A routine's run that did not get through; the same `fate` again folds into a count. */
    data class Routine(override val id: String, val routineId: String, val name: String, val fate: RoutineFate, override val ts: String?) : BotItem
    /** A closed secret card: "Sent GH_TOKEN to <task>", "Saved…", "Declined…". Never the value. */
    data class Secret(override val id: String, val answer: SecretAnswer, override val ts: String?) : BotItem
}

/**
 * What the viewer pages through when [ref] is tapped in a bot's chat: every picture in the reply
 * holding it, as the desktop's `MessageMedia` does, or every picture the reader sent. `null` where
 * neither holds it, and the picture opens alone.
 */
fun botShots(items: List<BotItem>, ref: ImageRef): List<Shot>? {
    // A reply to another bot draws no bubble, so none of its pictures are on screen.
    for (item in items) if (item is BotItem.Assistant && item.repliedTo.isEmpty()) {
        // One page per picture: a tap finds it by ref, so a repeat would open on the first.
        val seen = mutableSetOf<ImageRef>()
        val shots = messageShots(item.text).filter { seen.add(it.ref) }
        if (shots.any { it.ref == ref }) return shots
    }
    val sent = items.filterIsInstance<BotItem.User>().flatMap { it.images }.map { Shot(it, "Image", it.path ?: it.url) }
    return sent.takeIf { s -> s.any { it.ref == ref } }
}

/** A drawn row: an item, or a run of one sort folded into one line. */
sealed interface BotRow {
    val id: String
    val ts: String?

    data class One(val item: BotItem) : BotRow {
        override val id get() = item.id
        override val ts get() = item.ts
    }
    /** "Messaged", one send or more. */
    data class Talk(override val id: String, val items: List<BotItem.Sent>) : BotRow {
        override val ts get() = items.first().ts
    }
    /** Two or more things learned. */
    data class Lessons(override val id: String, val items: List<BotItem.Learned>) : BotRow {
        override val ts get() = items.first().ts
    }
    /** Two or more tasks started. */
    data class Started(override val id: String, val items: List<BotItem.Task>) : BotRow {
        override val ts get() = items.first().ts
    }
    /** The same thing happening to one routine, once or more. */
    data class Routine(override val id: String, val items: List<BotItem.Routine>) : BotRow {
        override val ts get() = items.first().ts
    }
}

/** What a row says before a routine's name and after it: "Missed …", "Stopped … after 30m", "… failed". */
data class RoutineFate(val before: String?, val after: String?)

/** Null for an outcome a later server adds, which has no words here yet and draws nothing. */
fun routineFate(outcome: String, minutes: Int?): RoutineFate? = when (outcome) {
    "missed" -> RoutineFate("Missed", null)
    "timed_out" -> RoutineFate("Stopped", minutes?.let { "after ${it}m" })
    "failed" -> RoutineFate(null, "failed")
    else -> null
}

/** A bot that asked this one something with `dray bot send --ask`. */
data class AskingBot(val botId: String, val title: String)

/** The chat's items from one session's events. Task reports carry no row: the bot's reply already says what they held. */
fun botItems(events: List<AgentEvent>): List<BotItem> {
    val main = events.filter { it.isMain }
    val undone = mutableSetOf<String>()
    // Read whole first, since a reaction lands after its message; the newest wins.
    val reactions = mutableMapOf<String, String>()
    val mine = mutableMapOf<String, String>()
    // Tasks the server logged; a bot's call is read only for an id none names, as a log from before that event holds.
    val announced = mutableSetOf<String>()
    val started = mutableMapOf<String, MutableSet<Int>>()
    for (e in main) when (val p = e.payload) {
        is Payload.LearnedUndone -> undone += "${p.commit}\u0000${p.path}"
        is Payload.Reaction -> if (p.byUser) mine[p.messageId] = p.emoji else reactions[p.messageId] = p.emoji
        is Payload.TaskStarted -> announced += p.taskId.lowercase()
        is Payload.IssueApproved -> started.getOrPut(p.cardId) { mutableSetOf() } += p.number
        else -> {}
    }

    val items = mutableListOf<BotItem>()
    val starts = mutableSetOf<String>()
    val sends = mutableMapOf<String, List<SentTo>>()
    var review = false
    // Asks this turn will answer, where each landed and the asking chat's session: the server passes the
    // turn's last reply back unless the bot wrote to the asker itself, by bot or into that chat by id.
    data class Ask(val bot: AskingBot, val at: Int, val chat: String)
    val asks = mutableListOf<Ask>()
    for (e in main) {
        when (val p = e.payload) {
            is Payload.UserMessage -> {
                review = p.kickoff && p.text.startsWith("Review:")
                if (p.fromBot != null && p.fromAsk) asks += Ask(AskingBot(p.fromBot, p.fromTitle ?: ""), items.size, p.fromId.orEmpty().lowercase())
                when {
                    p.fromBot != null -> items += BotItem.BotMessage(
                        e.id, p.fromBot, p.fromTitle ?: "", stripSender(p.text, p.fromTitle, p.fromId, bot = true), e.ts,
                    )
                    p.fromId != null -> {}
                    !p.kickoff -> items += BotItem.User(e.id, p.text, p.images, reactions[e.id], e.ts, p.replyTo)
                }
            }
            is Payload.AssistantText -> if (p.text.isNotBlank() && !review) items += BotItem.Assistant(e.id, p.text, e.ts, mine[e.id], e.sessionId)
            is Payload.Error -> items += BotItem.Notice(e.id, p.message, e.ts)
            is Payload.MergeCardPosted -> items += BotItem.Card(e.id, p.card, e.ts)
            is Payload.IssueCardPosted -> items += BotItem.Issues(e.id, e.sessionId, p.card, started[e.id].orEmpty(), e.ts)
            is Payload.TaskStarted -> items += BotItem.Task(e.id, p.taskId.lowercase(), p.title, e.ts)
            is Payload.SecretAnswered -> if (p.answer.draws) items += BotItem.Secret(e.id, p.answer, e.ts)
            is Payload.Learned -> for (f in p.files) {
                items += BotItem.Learned("${e.id}:${f.path}", e.sessionId, f, p.commit, "${p.commit}\u0000${f.path}" in undone, e.ts)
            }
            is Payload.RoutineOutcome -> routineFate(p.outcome, p.minutes)?.let {
                items += BotItem.Routine(e.id, p.routineId, p.name, it, e.ts)
            }
            is Payload.TurnCompleted -> {
                // A review ends with its turn: a hand-back's turn logs no prompt (#2239).
                review = false
                val replyAt = items.indexOfLast { it is BotItem.Assistant }
                val answered = asks.filter { it.at <= replyAt }.map { it.bot }
                asks.clear()
                if (!p.failed) {
                    if (answered.isNotEmpty()) items[replyAt] = (items[replyAt] as BotItem.Assistant).copy(repliedTo = answered)
                    continue
                }
                val said = p.finalText?.trim().orEmpty()
                // The harness says a failure twice; the red row wins.
                val last = items.lastOrNull()
                if (said.isNotEmpty() && last is BotItem.Assistant && last.text.trim() == said) items.removeAt(items.lastIndex)
                items += BotItem.Notice(e.id, said.ifEmpty { "Turn failed" }, e.ts)
            }
            is Payload.ToolStarted -> {
                val cmd = command(p.input) ?: continue
                val plain = unquoted(cmd)
                if (startsSession.containsMatchIn(plain)) starts += p.callId
                val s = sentMessages(cmd, plain)
                if (s.isNotEmpty()) sends[p.callId] = s
            }
            is Payload.ToolCompleted -> {
                if (p.result.isError) continue
                if (p.callId in starts) taskIdLine.find(p.result.text)?.let { m ->
                    val id = m.groupValues[1].lowercase()
                    if (id !in announced) items += BotItem.Task(p.callId, id, null, e.ts)
                }
                val botIds = botSentLine.findAll(p.result.text).map { it.groupValues[1].lowercase() }.toMutableList()
                sends[p.callId].orEmpty().forEachIndexed { i, s ->
                    val key = "${p.callId}:$i"
                    if (s.bot) {
                        val botId = botIds.removeFirstOrNull()
                        asks.removeAll { it.bot.botId == botId || it.bot.botId == s.target || it.bot.title.equals(s.target, ignoreCase = true) }
                        items += BotItem.BotSent(key, s.target, botId, e.ts)
                    } else {
                        asks.removeAll { it.chat.startsWith(s.target.lowercase()) }
                        items += BotItem.Sent(key, s.target, e.ts)
                    }
                }
            }
            else -> {}
        }
    }
    return items
}

/**
 * Folds each run of messages to tasks, of things learned or of tasks started, with nothing between,
 * into one row. Sorts never mix, and one lesson or one task stays a row of its own. A routine's
 * outcome folds only onto the same one of the same routine. The desktop's `rows` in `items.rs`.
 *
 * `held` are the ids rows were drawn under before. A run keeps the one it had when an older page adds
 * to its start, and with it the reader's place and whether they had it open.
 */
fun botRows(items: List<BotItem>, held: Set<String> = emptySet()): List<BotRow> {
    fun sort(item: BotItem) = when (item) {
        is BotItem.Sent -> 0
        is BotItem.Learned -> 1
        is BotItem.Task -> 2
        is BotItem.Routine -> item.routineId to item.fate
        else -> null
    }
    val runs = mutableListOf<MutableList<BotItem>>()
    for (item in items) {
        val last = runs.lastOrNull()
        if (last != null && sort(item) != null && sort(last[0]) == sort(item)) last += item
        else runs += mutableListOf(item)
    }
    return runs.map { run ->
        val id = (run.firstOrNull { it.id in held } ?: run[0]).id
        when {
            run[0] is BotItem.Sent -> BotRow.Talk(id, run.filterIsInstance<BotItem.Sent>())
            run[0] is BotItem.Routine -> BotRow.Routine(id, run.filterIsInstance<BotItem.Routine>())
            run.size == 1 -> BotRow.One(run[0])
            run[0] is BotItem.Learned -> BotRow.Lessons(id, run.filterIsInstance<BotItem.Learned>())
            else -> BotRow.Started(id, run.filterIsInstance<BotItem.Task>())
        }
    }
}

/** Where unread replies begin: the first of the bot's replies after the reader's own last message. The desktop's `firstUnread`. */
fun firstUnread(items: List<BotItem>): String? {
    var mark: String? = null
    for (item in items) when (item) {
        is BotItem.User -> mark = null
        is BotItem.Assistant -> if (mark == null) mark = item.id
        else -> {}
    }
    return mark
}

/** Whether `unreadStart` could say: null while not yet known, else `at` (itself null for "settled, none"). */
data class Unread(val at: String?)

/**
 * Where unread replies begin among the items up to `upTo`, the last one the chat held when it
 * opened. Null while not yet known: the reader's last message may sit above what is loaded, so it
 * waits for one of theirs or the whole chat (`complete`). The desktop's `unreadStart`.
 */
fun unreadStart(items: List<BotItem>, upTo: String, complete: Boolean): Unread? {
    val i = items.indexOfFirst { it.id == upTo }
    val seen = if (i >= 0) items.subList(0, i + 1) else items
    if (!complete && seen.none { it is BotItem.User }) return null
    return Unread(firstUnread(seen))
}

/** The tool the bot is on now, for the orb line: "Bash dray session new …". Null once its turn has no call left open. */
fun currentTool(events: List<AgentEvent>): String? {
    val done = mutableSetOf<String>()
    for (e in events.asReversed()) {
        if (!e.isMain) continue
        when (val p = e.payload) {
            is Payload.UserMessage, is Payload.TurnCompleted -> return null
            is Payload.ToolCompleted -> done += p.callId
            is Payload.ToolStarted -> if (p.callId !in done) {
                val label = toolLabel(p.name, pending = true)
                return toolSummary(p.name, p.toolType, p.input)?.let { "$label $it" } ?: label
            }
            else -> {}
        }
    }
    return null
}

/** Whether the newest prompt is Dray's hidden review, whose reply never draws. */
fun inReviewTurn(events: List<AgentEvent>): Boolean {
    for (e in events.asReversed()) {
        if (!e.isMain) continue
        val p = e.payload
        // A turn closed since the newest prompt: this one opened with none, like a hand-back's.
        if (p is Payload.TurnCompleted) return false
        if (p is Payload.UserMessage) return p.kickoff && p.text.startsWith("Review:")
    }
    return false
}

/** A reply as one plain line: no fences, heading marks, emphasis or link syntax (`previewLine`). */
fun previewLine(text: String): String {
    var s = text.replace(Regex("```[\\s\\S]*?```"), " ")
    s = s.replace(Regex("(?m)^\\s*(?:#{1,6}\\s+|>\\s?)+"), "")
    s = s.replace(Regex("[*`]+"), "")
    s = s.replace(Regex("\\[([^\\]]*)\\]\\([^)]*\\)"), "$1")
    return s.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
}

private fun fileKind(l: Lesson): String =
    mapOf("instructions" to "Rule", "skill" to "Skill", "memory" to "Memory")[l.kind] ?: "Lesson"

/** The grey word a run of lessons opens with: the kind they all are, new, changed or removed, else "Learned". */
fun runKind(lessons: List<Lesson>): String = lessons.map(::fileKind).distinct().singleOrNull() ?: "Learned"

/** "Rule", "New skill", "Removed memory": `lessonKind`. */
fun lessonKind(l: Lesson): String {
    val base = fileKind(l)
    return when (l.change) {
        "added" -> "New ${base.lowercase()}"
        "removed" -> "Removed ${base.lowercase()}"
        else -> base
    }
}

/** "Today 18:44", "Yesterday 18:44", "Tuesday 18:44", "Tue, Nov 10 18:21": the desktop's `chatTime`. */
fun chatTime(ms: Long, now: Long = System.currentTimeMillis(), zone: ZoneId = ZoneId.systemDefault()): String {
    val at = Instant.ofEpochMilli(ms).atZone(zone)
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val clock = at.format(DateTimeFormatter.ofPattern("HH:mm", Locale.getDefault()))
    val days = ChronoUnit.DAYS.between(at.toLocalDate(), today)
    return when {
        days == 0L -> "Today $clock"
        days == 1L -> "Yesterday $clock"
        now - ms < 6 * 86_400_000L -> "${at.format(DateTimeFormatter.ofPattern("EEEE", Locale.getDefault()))} $clock"
        at.year == Instant.ofEpochMilli(now).atZone(zone).year ->
            "${at.format(DateTimeFormatter.ofPattern("EEE, MMM d", Locale.getDefault()))} $clock"
        else -> "${at.format(DateTimeFormatter.ofPattern("EEE, MMM d, yyyy", Locale.getDefault()))} $clock"
    }
}

// Merge verdicts

/** Why a pull request can or cannot land; `mergeVerdict` in `pr.ts`. Prefixed so the PR sheet's own port never collides. */
enum class BotVerdict { Merged, Closed, Conflict, Unknown, Draft, Behind, Blocked, Unstable, Ready }

/**
 * The order is the whole logic: a closed PR's merge state is stale, a conflict outranks everything
 * open, a draft is stored where the statuses below it are what GitHub recomputes while it says `UNKNOWN`.
 */
fun verdictOf(pr: PrMark): BotVerdict {
    val mergeable = pr.mergeable ?: "UNKNOWN"
    val status = pr.mergeStateStatus ?: "UNKNOWN"
    return when {
        pr.state == "MERGED" -> BotVerdict.Merged
        pr.state == "CLOSED" -> BotVerdict.Closed
        mergeable == "CONFLICTING" || status == "DIRTY" -> BotVerdict.Conflict
        pr.isDraft -> BotVerdict.Draft
        mergeable == "UNKNOWN" -> BotVerdict.Unknown
        status == "BEHIND" -> BotVerdict.Behind
        status == "BLOCKED" -> BotVerdict.Blocked
        status == "UNSTABLE" -> BotVerdict.Unstable
        status == "UNKNOWN" -> BotVerdict.Unknown
        else -> BotVerdict.Ready
    }
}

/** `prStatus`'s key: checks speak before the merge state, since `BLOCKED` is usually them. */
fun prStatus(pr: PrMark): String {
    val v = verdictOf(pr)
    return when {
        v == BotVerdict.Merged -> "merged"
        v == BotVerdict.Closed -> "closed"
        v == BotVerdict.Conflict -> "conflict"
        pr.checksState == "FAILING" -> "checksFailing"
        pr.checksState == "RUNNING" -> "checksRunning"
        v == BotVerdict.Draft -> "draft"
        pr.reviewDecision == "CHANGES_REQUESTED" -> "changesRequested"
        pr.reviewDecision == "REVIEW_REQUIRED" -> "needsReview"
        v == BotVerdict.Unstable -> "checksFailing"
        v == BotVerdict.Unknown -> "unknown"
        v == BotVerdict.Behind -> "behind"
        v == BotVerdict.Blocked -> "blocked"
        else -> "ready"
    }
}

/** What the merge card says for work the task left running past its turn: the one job's name, else how many. */
fun runningLabel(tasks: List<com.yogesh.dray.wire.BackgroundTask>): String? {
    if (tasks.isEmpty()) return null
    val name = if (tasks.size == 1) tasks[0].description?.trim().orEmpty() else ""
    return name.ifEmpty { tasks.size.toString() }
}

// Reading the bot's commands

data class SentTo(val target: String, val bot: Boolean)

private val startsSession = Regex("\\bdray\\s+(session\\s+new|new)\\b")
private val taskIdLine = Regex("(?im)^\\s*([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\\s*$")
/** What `dray bot send` prints, in `apps/cli/src/bot.rs`. */
private val botSentLine = Regex("(?im)^(?:Sent to|Queued for) bot \".*\" \\(([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\\)\\.$")
/** A session id, or a prefix of one long enough to name it. */
private val sessionIdLike = Regex("(?i)^[0-9a-f][0-9a-f-]{7,}$")
/** Where a `dray` command may start; the words after it say whether it sends. */
private val drayRe = Regex("\\bdray(?=[ \\t])")
private val heredocRe = Regex("<<-?[ \\t]*(['\"]?)(\\w+)\\1[^\\n]*\\n[\\s\\S]*?\\n[ \\t]*\\2(?=[ \\t]*(?:\\n|\\)|$))")
private val subshellRe = Regex("\\$\\(\\s*\\w+\\s+")
private val openerRe = Regex("(?<!<)<<(?!<)-?[ \\t]*(?:'([^'\\n]+)'|\"([^\"\\n]+)\"|([^\\s'\"<>;&|()]+))")

/** A Bash call's command: a string, or argv joined. */
private fun command(input: JsonElement): String? {
    val c = input["command"] ?: return null
    c.str?.let { return it }
    val parts = c.arr
    return if (parts.isEmpty() && c !is kotlinx.serialization.json.JsonArray) null else parts.mapNotNull { it.str }.joinToString(" ")
}

/** The length of `re`'s match starting exactly at `at`, or 0: JS's sticky flag. */
private fun stuck(re: Regex, s: String, at: Int): Int {
    if (at > s.length) return 0
    return re.matchAt(s, at)?.value?.length ?: 0
}

/**
 * `cmd` with every quoted string, escape and heredoc blanked to spaces, so a `dray … send` spelled
 * inside a message is never read as a command. Same length, so an index into it is an index into `cmd`.
 */
fun unquoted(cmd: String): String {
    val n = cmd.length
    val out = StringBuilder(n)
    var i = 0
    fun blank(end: Int) {
        while (i < end) { out.append(if (cmd[i] == '\n') '\n' else ' '); i++ }
    }
    val bodies = mutableListOf<String>()
    while (i < n) {
        val c = cmd[i]
        val m = if (c == '<') openerRe.matchAt(cmd, i) else null
        if (m != null) {
            bodies += (1..3).firstNotNullOfOrNull { m.groups[it]?.value } ?: ""
            blank(i + m.value.length)
        } else if (c == '\n' && bodies.isNotEmpty()) {
            out.append(c)
            i++
            for (word in bodies) {
                val close = Regex("(?m)^[ \\t]*${Regex.escape(word)}[ \\t]*$\\n?")
                // Unclosed, bash reads the body to the end of input and runs none of it.
                val hit = close.find(cmd, i)
                blank(hit?.let { it.range.last + 1 } ?: n)
            }
            bodies.clear()
        } else if (c == '\\') {
            blank(minOf(i + 2, n))
        } else if (c == '\'') {
            val end = cmd.indexOf('\'', i + 1)
            blank(if (end < 0) n else end + 1)
        } else if (c == '"') {
            var j = i + 1
            while (j < n && cmd[j] != '"') {
                val sub = if (cmd[j] == '$') stuck(subshellRe, cmd, j) else 0
                val inner = if (sub > 0) stuck(heredocRe, cmd, j + sub) else 0
                j += if (cmd[j] == '\\') 2 else if (inner > 0) sub + inner else 1
            }
            blank(minOf(j + 1, n))
        } else {
            out.append(c)
            i++
        }
    }
    return out.toString()
}

/**
 * Every `dray session send` and `dray bot send` in one command, with who to. A session send to
 * anything but an id — a loop's `"$id"` — is skipped rather than drawn as a task that opens nothing.
 */
fun sentMessages(cmd: String, plain: String): List<SentTo> {
    val out = mutableListOf<SentTo>()
    for (m in drayRe.findAll(plain)) {
        val words = drayWords(cmd, m.range.last + 1) ?: continue
        // `dray send` is `dray session send` spelled short.
        val bot = words.firstOrNull() == "bot"
        val path = when {
            words.firstOrNull() == "send" -> 1
            (bot || words.firstOrNull() == "session") && words.getOrNull(1) == "send" -> 2
            else -> continue
        }
        val target = words.getOrNull(path) ?: continue
        // No message after the target is no send.
        if (words.size < path + 2) continue
        if (!bot && !sessionIdLike.matches(target)) continue
        out += SentTo(target, bot)
    }
    return out
}

/**
 * The words of the one `dray` command whose arguments start at [start], with the send commands'
 * options taken out wherever clap lets them sit: the global `--machine <name>` or
 * `--machine=<name>` (apps/cli/src/main.rs), `bot send`'s `--ask` (apps/cli/src/bot.rs), and a
 * `--` ending them. Stops at the command's end or once it holds a send's target and message;
 * `null` for `--help`, which sends nothing.
 */
private fun drayWords(cmd: String, start: Int): List<String>? {
    val n = cmd.length
    var at = start
    val words = mutableListOf<String>()
    var options = true
    var machine = false
    // `send <target> <message>`, or `session send …` and `bot send …`.
    while (words.size < if (words.firstOrNull() == "send") 3 else 4) {
        // A `\` line continuation is space to the shell.
        while (at < n && (cmd[at] == ' ' || cmd[at] == '\t' || cmd.startsWith("\\\n", at))) at += if (cmd[at] == '\\') 2 else 1
        if (at >= n || cmd[at] in ";&|\n") break
        val (v, length) = shellWord(cmd, at)
        if (length == 0) break
        at += length
        when {
            machine -> machine = false
            !options -> words += v
            v == "--" -> options = false
            v == "--machine" -> machine = true
            v == "-h" || v == "--help" -> return null
            v != "--ask" && !v.startsWith("--machine=") -> words += v
        }
    }
    return words
}

/**
 * The shell word at [at] in [cmd], unquoted, and how much of [cmd] it took. Only the target and
 * the options are read for their value, so a message whose quoting this misreads costs nothing.
 */
private fun shellWord(cmd: String, at: Int): Pair<String, Int> {
    val n = cmd.length
    val out = StringBuilder()
    var i = at
    while (i < n && !cmd[i].isWhitespace() && cmd[i] !in ";&|") {
        when (cmd[i]) {
            '\'' -> {
                val end = cmd.indexOf('\'', i + 1).let { if (it < 0) n else it }
                out.append(cmd, i + 1, end)
                i = minOf(end + 1, n)
            }
            '"' -> {
                i++
                while (i < n && cmd[i] != '"') {
                    if (cmd[i] == '\\' && i + 1 < n) i++
                    out.append(cmd[i++])
                }
                i = minOf(i + 1, n)
            }
            '\\' -> {
                if (i + 1 < n) out.append(cmd[i + 1])
                i = minOf(i + 2, n)
            }
            else -> out.append(cmd[i++])
        }
    }
    return out.toString() to (i - at)
}
