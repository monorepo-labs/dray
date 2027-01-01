package com.yogesh.dray.store

import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.ProjectKey
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.ownPrUnder
import com.yogesh.dray.model.prStatus
import com.yogesh.dray.model.sessionBranch
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.BotPreview
import com.yogesh.dray.wire.BotStalls
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.HeldFlag
import com.yogesh.dray.wire.LastKnown
import com.yogesh.dray.wire.Library
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.Queued
import com.yogesh.dray.wire.Routine
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.Snapshot
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.StallRow
import com.yogesh.dray.wire.StatusEvent
import com.yogesh.dray.wire.arr
import com.yogesh.dray.wire.bool
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.int
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.sentFrom
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.str
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import java.util.UUID

// The bot half of iOS's Store.swift: bot chats, their tasks, previews, stalls and agent switches.

/** An agent and model picked in a bot's sheet, waiting for the chat's next message. */
data class AgentPick(val harness: String, val model: String)

/** What the store holds for bots beyond the list itself. */
class BotState {
    /** Each bot chat's newest reply and unread count, read off the log's end by its server. */
    val previews = mutableStateMapOf<SessionKey, BotPreview>()
    /** Each server's "Waiting on you" cards by bot id, where it judges them (#1259); absent is a server too old to. */
    val stallCards = mutableStateMapOf<String, Map<String, BotStalls>>()
    /**
     * Flags each server holds for sessions on machines that are down, by session id. The desktop
     * draws This Mac's over every row (`overlayHeld`), and a sandbox deleted after its PR merged
     * never takes the write, so without them a task the desktop settled stays on the phone's list for good.
     */
    val held = mutableStateMapOf<String, Map<String, HeldFlag>>()
    /** Every card's [BotStalls.lastKnown], by session id. */
    val lastKnown by derivedStateOf { stallCards.values.flatMap { it.values }.flatMap { it.lastKnown }.associateBy { it.sessionId } }
    /** A chat's agent and model for its next message, a bot's or a task's: the desktop's `unsentPicks`. */
    val unsent = mutableStateMapOf<SessionKey, AgentPick>()
    /** The session an agent switch goes to, minted once and kept until it lands. */
    internal val switches = mutableMapOf<SessionKey, SessionKey>()
    /** Per server, moves on each `routines_changed`: an open routines list reads again. */
    val routinesRevision = mutableStateMapOf<String, Int>()
    /** Per server, moves on each `library_changed`: an open Library reads again. */
    val libraryRevision = mutableStateMapOf<String, Int>()
    /** Tasks whose subtasks are all shown in a bot's Tasks list, which closes on every task it opens. */
    var unfolded by mutableStateOf(emptySet<String>())
    /** What the merge card poster remembers between passes: AutoMerge.kt. */
    internal val mergeCards = MergeCardPoster()
}

/** A bot's routines; null where the read failed, which keeps what is on screen. */
suspend fun Store.routines(server: String, botId: String): List<Routine>? =
    runCatching { decodeList<Routine>(call(server, "list_routines", jsonOf("botId" to botId))) }.getOrNull()

/** Turns a routine off or on. Throws why it could not. */
suspend fun Store.setRoutinePaused(server: String, id: String, paused: Boolean) {
    call(server, "set_routine_paused", jsonOf("id" to id, "paused" to paused))
}

/** Deletes a routine. Throws why it could not. */
suspend fun Store.deleteRoutine(server: String, id: String) {
    call(server, "delete_routine", jsonOf("id" to id))
}

/**
 * Renames a routine and rewrites its instructions, keeping its id, schedule and paused state. The
 * server trims both and refuses an empty one or a name the bot already uses; one from before
 * `update_routine` answers `unknown command`. Throws why, else answers the routine as saved.
 */
suspend fun Store.updateRoutine(server: String, id: String, name: String, prompt: String): Routine? = try {
    decodeOrNull<Routine>(call(server, "update_routine", jsonOf("id" to id, "name" to name, "prompt" to prompt)))
} catch (e: Exception) {
    throw if (e.message.orEmpty().contains("unknown command")) DrayError("Update ${name(server)} to edit routines.") else e
}

/**
 * A bot's Library (#1741). Null where the read failed, which keeps what is on screen; empty from a
 * server too old to keep one, which answers `unknown command` and so draws no section.
 */
suspend fun Store.library(server: String, botId: String): Library? = try {
    decodeOrNull<Library>(call(server, "list_library", jsonOf("botId" to botId)))
} catch (e: Exception) {
    if (e.message.orEmpty().contains("unknown command")) Library() else null
}

/** Pins a Library row to the top, or unpins it. `key` is `doc:<rel>` or `item:<id>`. Throws why it could not. */
suspend fun Store.setLibraryPinned(server: String, botId: String, key: String, pinned: Boolean) {
    call(server, "set_library_pinned", jsonOf("botId" to botId, "key" to key, "pinned" to pinned))
}

/** Takes an item the bot filed out of its Library. Throws why it could not. */
suspend fun Store.removeLibraryItem(server: String, botId: String, id: String) {
    call(server, "remove_library_item", jsonOf("botId" to botId, "id" to id))
}

/** A doc's text, read whole; the server refuses one past 1 MB or not UTF-8, and says why. */
suspend fun Store.readDoc(server: String, path: String): String = call(server, "read_doc", jsonOf("path" to path)).str.orEmpty()

/**
 * Writes a doc back. `expect` is the text the editor opened on, and the server answers false
 * without writing where the file no longer holds it; null writes regardless.
 */
suspend fun Store.saveDoc(server: String, path: String, text: String, expect: String?): Boolean =
    call(server, "save_doc", jsonOf("path" to path, "text" to text, "expect" to expect)).str != "stale"

/** A bot's task that waits on the reader: a PR ready to merge, or a task gone quiet. */
data class Stall(
    val task: SessionKey,
    val item: SessionItem,
    val pr: PrMark?,
    val ready: Boolean,
    /** Set on a row the bot's server judged, whose key it names. */
    val judged: StallRow? = null,
    /** Whether the phone holds the task itself, rather than only its server's word. */
    val held: Boolean = true,
) {
    val id: String get() = judged?.key ?: "${task.id}:${if (ready) "ready:${pr?.number ?: 0}" else "waiting"}:${item.modified}"
    /** A ready PR GitHub is working out again: drawn, not mergeable. */
    val checking: Boolean get() = judged?.checking ?: false
    /** Nothing to open: its machine is down, or one this phone holds no link to. */
    val offline: Boolean get() = judged?.let { it.offline || it.machine != null && !held } ?: false
}

/** How long a task sits before it counts as waiting (`STALL_MS`), for a server too old to judge. */
private const val STALL_AFTER_MS = 5 * 60_000L

/** Every live server's bots, placed ones by `order`, then the rest as listed: servers in turn, each in its own order. */
val Store.allBots: List<Pair<String, Bot>> get() = orderBots(live.flatMap { s -> bots[s.id].orEmpty().map { s.id to it } })

/** Sorts by `order`, unplaced last; `sortedBy` is stable, so ties keep the listed order. */
fun orderBots(bots: List<Pair<String, Bot>>): List<Pair<String, Bot>> = bots.sortedBy { it.second.order ?: Long.MAX_VALUE }

/** A bot's chat: every unsettled session in its folder, oldest first. The newest is the one a reply goes to. */
fun Store.botChat(server: String, bot: Bot): List<SessionKey> =
    items.filter { (k, v) -> k.server == server && v.archived != true && v.routineRun == null && samePath(v.cwd, bot.path) }
        .entries.sortedBy { it.value.created ?: it.value.modified }.map { it.key }

/**
 * `item` with `flag` drawn over it, the desktop's `overlayHeld`. Bringing a task back restarts its
 * clock, which its server does with `modified` once the flag lands, so the held time stands in until then.
 */
fun overlayHeld(item: SessionItem, flag: HeldFlag?): SessionItem {
    if (flag == null) return item
    val at = parseDate(flag.at)
    val modified = if (flag.aside == false && at != null && at > (parseDate(item.modified) ?: 0)) flag.at!! else item.modified
    return item.copy(aside = flag.aside ?: item.aside, pinned = flag.pinned ?: item.pinned, archived = flag.archived ?: item.archived, modified = modified)
}

/**
 * `item`, a copy from before its machine went down, with what that machine last told the bot's
 * server. Bringing a task back moves `modified` and setting it aside does not, so of two copies as
 * old as each other the one set aside is the later.
 */
fun overlayLastKnown(item: SessionItem, known: LastKnown?): SessionItem {
    if (known == null) return item
    if (known.archived) return item.copy(archived = true)
    val theirs = parseDate(known.modified) ?: return item
    val ours = parseDate(item.modified) ?: 0
    if (theirs < ours || theirs == ours && (item.archived == true || item.aside == true && known.aside != true)) return item
    return item.copy(
        aside = known.aside ?: item.aside, pinned = known.pinned ?: item.pinned, archived = false,
        modified = if (theirs > ours) known.modified!! else item.modified,
    )
}

/**
 * `item` as every list files it. What its machine last said goes on only until that machine's own
 * list is read. A held flag goes over all, as a change on its way there: any server's, keyed by
 * session id alone, since the server holding one is never the row's.
 */
fun Store.overlaid(key: SessionKey, item: SessionItem): SessionItem {
    val known = if (key.server in vouched) item else overlayLastKnown(item, botState.lastKnown[item.sessionId])
    return if (botState.held.isEmpty()) known else overlayHeld(known, botState.held.values.firstNotNullOfOrNull { it[item.sessionId] })
}

/** The row every list draws for `key`. */
fun Store.task(key: SessionKey): SessionItem? = items[key]?.let { overlaid(key, it) }

/** Every row as the lists file it. */
fun Store.overlaidItems(): Map<SessionKey, SessionItem> =
    if (botState.held.isEmpty() && botState.lastKnown.isEmpty()) items else items.mapValues { overlaid(it.key, it.value) }

/**
 * `key`'s PR, unless it shares the PR of the task it hangs under: a subtask on its parent's branch
 * answers for none ([ownPrUnder]).
 */
fun Store.taskPr(key: SessionKey, item: SessionItem): PrMark? {
    fun keyOf(id: String) = SessionKey(key.server, id).takeIf { it in items } ?: items.keys.firstOrNull { it.id == id }
    return ownPrUnder(item, prMark(key, item), { id -> keyOf(id)?.let(::task) }) { p -> keyOf(p.sessionId)?.let { prMark(it, p) } }
}

internal suspend fun Store.loadHeld(server: String) {
    // A server from before #1050 answers `unknown command`, and holds nothing.
    val list = runCatching { decodeList<HeldFlag>(call(server, "held_session_flags")) }.getOrNull() ?: return
    keepHeld(server, list)
}

private fun Store.keepHeld(server: String, list: List<HeldFlag>) {
    val next = list.associateBy { it.sessionId }
    if (botState.held[server].orEmpty() == next) return
    if (next.isEmpty()) botState.held.remove(server) else botState.held[server] = next
}

/**
 * A bot's tasks at any depth under any of its chat's sessions, newest created first at each level;
 * settled ones drop, held settles included, and a sub-task of one hangs under the session that
 * adopted it. Every live server's, since `--machine` puts a task on another one that still names
 * the bot's session as its parent.
 */
fun Store.botTasks(chat: List<SessionKey>): List<SessionKey> {
    val shown = overlaidItems()
    // One copy per id: a machine paired directly and shared too lists a task twice.
    val copies = mutableMapOf<String, Pair<SessionKey, SessionItem>>()
    for ((key, item) in shown) {
        if (item.archived == true || item.routineRun != null || item.parentSessionId == null || item.parentSessionId == item.sessionId) continue
        val kept = copies[item.sessionId]
        if (kept != null && serverState[kept.first.server] == ConnState.Connected) continue
        copies[item.sessionId] = key to item
    }
    val live = shown.filter { it.value.archived != true }.keys.map { it.id }.toSet()
    val kids = mutableMapOf<String, MutableList<Pair<SessionKey, SessionItem>>>()
    for (copy in copies.values) {
        val parent = copy.second.parentSessionId
        val p = parent?.takeIf { it in live } ?: copy.second.adoptedBy ?: parent ?: continue
        kids.getOrPut(p) { mutableListOf() } += copy
    }
    val out = mutableListOf<SessionKey>()
    val seen = chat.map { it.id }.toMutableSet()
    fun walk(ids: List<String>) {
        val level = ids.flatMap { kids[it].orEmpty() }.sortedByDescending { it.second.created ?: it.second.modified }
        for (kid in level) if (seen.add(kid.second.sessionId)) {
            out += kid.first
            walk(listOf(kid.second.sessionId))
        }
    }
    walk(chat.reversed().map { it.id })
    return out
}

/** A group in a bot's Tasks sheet, in the order drawn: what the reader acts on first. Set aside takes no label, its faded rows already say it. */
enum class TaskState(val label: String?) {
    Pinned("Pinned"), Asking("Needs you"), Ready("Ready to merge"), Soon("Almost ready"), Idle("Idle"), Busy("Working"), Aside(null),
}

data class TaskGroup(val state: TaskState, val rows: List<SessionKey>)

/**
 * The desktop's `taskRuns` (#1889): pinned, then one group per state that has rows, set aside last.
 * A short list and lone rows still split, since the label is the heading a lone row used to read as.
 * `state` is the row's `rowState`, never Pinned or Aside; `tasks` keep their order within a group.
 */
fun taskGroups(tasks: List<Pair<SessionKey, SessionItem>>, state: (SessionKey, SessionItem) -> TaskState): List<TaskGroup> {
    val ranked = tasks.map { (k, item) -> Triple(k, item, state(k, item)) }
    // Setting aside unpins, so the two never meet.
    val pinned = ranked.filter { it.second.pinned == true && it.second.aside != true }
    val aside = ranked.filter { it.second.aside == true }
    val rest = ranked.filter { it.second.aside != true && it.second.pinned != true }
    return (listOf(TaskGroup(TaskState.Pinned, pinned.sortedBy { it.third }.map { it.first })) +
        TaskState.entries.filter { it != TaskState.Pinned && it != TaskState.Aside }
            .map { s -> TaskGroup(s, rest.filter { it.third == s }.map { it.first }) } +
        TaskGroup(TaskState.Aside, aside.sortedBy { it.third }.map { it.first }))
        .filter { it.rows.isNotEmpty() }
}

/** The first card each hidden one of `tasks` is stopped on, drawn in the chat that started it. */
fun Store.hiddenAsks(tasks: List<SessionKey>): List<Pair<SessionKey, AgentEvent>> =
    tasks.mapNotNull { k -> if (items[k]?.hidden == true) asks[k]?.firstOrNull()?.let { k to it } else null }

suspend fun Store.loadPreviews(server: String) {
    val chats = bots[server].orEmpty().mapNotNull { botChat(server, it).lastOrNull() }
    if (chats.isEmpty()) return
    val read = runCatching { call(server, "bot_previews", jsonOf("sessionIds" to chats.map { it.id })) }.getOrNull() as? JsonObject ?: return
    for ((id, p) in read) decodeOrNull<BotPreview>(p)?.let { botState.previews[SessionKey(server, id)] = it }
}

/** Reads a repo's PR marks if none are held, for a merge card or task on a repo no row lists. */
suspend fun Store.ensureMarks(server: String, path: String) = loadMarks(server, force = false, only = setOf(path))

/** Whether a repo's marks have been read at all: a PR missing from them then is one GitHub no longer lists. */
fun Store.marksRead(server: String, path: String) = marks[ProjectKey(server, path)] != null

/**
 * Lands a bot task's PR. The server settles the task and removes its worktree once it lands
 * (`settle`); a server from before that answers null, and the task is settled from here.
 */
suspend fun Store.mergeTask(server: String, taskId: String, cwd: String, number: Int, branch: String, method: String): Boolean =
    outlive { mergeNow(server, taskId, cwd, number, branch, method) }

private suspend fun Store.mergeNow(server: String, taskId: String, cwd: String, number: Int, branch: String, method: String): Boolean {
    val settling = try {
        call(server, "merge_pr", jsonOf("cwd" to cwd, "number" to number, "method" to method, "settle" to taskId), timeoutMs = 120_000)
    } catch (e: Exception) {
        lastError = e.message
        return false
    }
    loadMarks(server, force = true, only = setOf(cwd))
    val key = SessionKey(server, taskId)
    val item = items[key]
    if (settling.bool == true || item == null || item.archived == true || item.busy) return true
    val removed = item.worktreeRemoved ?: false
    val observed = if (removed) null else runCatching { call(server, "work_status", jsonOf("cwd" to item.cwd))["branch"].str }.getOrNull()
    if (!removed && observed == null) return true
    if (sessionBranch(item.branch, item.worktreeName, removed, observed) != branch) return true
    runCatching { call(server, "set_session_flags", jsonOf("sessionId" to taskId, "archived" to true)) }
    if (item.worktreeName != null && !removed) {
        val d = runCatching { call(server, "worktree_disposition", jsonOf("sessionId" to taskId)) }.getOrNull()
        if (d != null && (d["exists"].bool == false || (d["changedFiles"].int == 0 && d["unpushedCommits"].int == 0))) {
            runCatching { call(server, "remove_session_worktree", jsonOf("sessionId" to taskId)) }
        }
    }
    return true
}

/**
 * Hands issue `number` of the issue card `cardId` to the chat's agent (`approve_issue`). The server
 * logs `issue_approved` once the agent is told, which is what turns the tile to Started. Answers
 * why it could not, or null.
 */
suspend fun Store.approveIssue(key: SessionKey, cardId: String, number: Int): String? = try {
    call(key.server, "approve_issue", jsonOf("sessionId" to key.id, "cardId" to cardId, "number" to number))
    null
} catch (e: Exception) {
    e.message ?: "The server didn't answer."
}

/**
 * A bot chat's reply. Another `harness` than the chat runs is an agent switch: a new session in
 * the bot's folder, which the server hands the chat so far. Answers the session it went to.
 */
suspend fun Store.botSend(
    key: SessionKey, text: String, harness: String?, model: String?, effort: String?, stance: String?, fast: Boolean?,
    replyTo: ReplyRef? = null, files: List<Picked> = emptyList(),
): SessionKey? = sending(key) {
    botSendNow(key, text, harness, model, effort, stance, fast, replyTo, files).also {
        // A plain reply's own send emptied the box: twice would take words typed since.
        if (it != null && it != key) wentOut(key, text, replyTo, files)
    }
}

private suspend fun Store.botSendNow(
    key: SessionKey, text: String, harness: String?, model: String?, effort: String?, stance: String?, fast: Boolean?, replyTo: ReplyRef?,
    files: List<Picked>,
): SessionKey? {
    val item = items[key] ?: return null
    if (harness == null || harness == item.harness) {
        return if (send(key, text, model, effort, stance, fast, effortMoved = effort != null, replyTo = replyTo, files = files)) key.also { botState.unsent.remove(key) } else null
    }
    // An agent switch on a paused Cloud machine wakes it as a plain send does.
    wake(key.server)
    var out: LostSend? = null
    return try {
        val fresh = decodeOrNull<SessionItem>(call(key.server, "get_session_by_id", jsonOf("sessionId" to key.id, "turns" to 0)))
            ?: throw DrayError("Session not found")
        created(key.server, fresh)
        val going = trays.outgoing(key.server, text, files)
        // One id per switch, kept across retries: a switch whose reply was lost already made its session.
        var to = botState.switches[key] ?: SessionKey(key.server, UUID.randomUUID().toString())
        botState.switches[key] = to
        val first = lostCalls.sends[key]?.takeIf { it.to == to }
        var made: SessionItem?
        while (true) {
            val landing = first?.landing?.isActive == true
            made = runCatching { decodeOrNull<SessionItem>(call(key.server, "get_session_by_id", jsonOf("sessionId" to to.id, "turns" to 0))) }.getOrNull()
            // Not listed yet is not never: a second session would run the words twice.
            if (made != null || !landing) break
            delay(1_000)
        }
        if (made != null) {
            created(key.server, made)
            // The index entry lands before the agent starts: the words landed only if its log holds them.
            val log = Snapshot.decode(call(key.server, "get_session_by_id", jsonOf("sessionId" to to.id, "turns" to 8)))
            val said = log?.events.orEmpty().mapNotNull { it.payload as? Payload.UserMessage }
            if (said.isNotEmpty()) {
                lostCalls.sends.remove(key)
                // Other words than the ones that landed are a message of their own, for the session those made.
                if (said.none(going::isLogged) && !send(to, text, replyTo = replyTo, files = files)) {
                    // Sent from this chat's box, which empties once they are seen there.
                    lostSend(to, text)?.let { lostCalls.sends[key] = it }
                    return null
                }
                return switched(key, to)
            }
            if (made.busy) throw DrayError("The switch is still starting. Try again in a moment.")
            // Its agent never started: a new one, rather than resume a thread that was never made.
            to = SessionKey(key.server, UUID.randomUUID().toString())
            botState.switches[key] = to
        }
        // The desktop's rule: the old agent's turn would be cut off by the switch.
        if (fresh.busy) throw DrayError("Wait for this turn to end to switch agent.")
        out = LostSend(to, going, replyTo, files, landing = scope.launch { delay(lostCalls.startLandsMs) })
        lostCalls.sends[key] = out
        val reply = call(
            key.server, "send_msg",
            jsonOf(
                "sessionId" to to.id, "prompt" to text, "attachmentPaths" to going.paths,
                "harness" to harness, "model" to (model ?: Picks.defaultModel[harness] ?: ""), "effort" to effort,
                "permissionMode" to Picks.stanceFor(harness, stance ?: fresh.permissionMode), "fast" to (fast ?: false),
                "cwd" to fresh.cwd, "branch" to null, "useWorktree" to false, "worktreeName" to null, "baseRef" to null,
                "isNewSession" to true, *sentFrom(), *replyArg(replyTo),
            ),
        )
        lostCalls.sends.remove(key)
        decodeOrNull<SessionItem>(reply["snapshot"])?.let { created(key.server, it) }
        decodeOrNull<Queued>(reply["queued"])?.let { q -> if (queued[to]?.contains(q) != true) queued[to] = queued[to].orEmpty() + q }
        sends[to] = (sends[to] ?: 0) + 1
        switched(key, to)
    } catch (e: Exception) {
        if (out != null && (e as? DrayError)?.answered == true) lostCalls.sends.remove(key)
        else if (out?.seen == true) {
            lostCalls.sends.remove(key)
            return switched(key, out.to)
        }
        lastError = e.message
        null
    }
}

/** An agent switch that landed: the next pick makes a session of its own. */
private fun Store.switched(key: SessionKey, to: SessionKey): SessionKey {
    botState.switches.remove(key)
    botState.unsent.remove(key)
    return to
}

/** Where a bot's first message waits, before it has a chat to be the draft of. */
fun botStartDraft(server: String, bot: Bot) = SessionKey(server, "bot-start-${bot.id}")

/** Starts a bot's chat with its first message, and empties the box it came from, what was typed since going to the chat's. Throws why it could not. */
suspend fun Store.startBotChat(server: String, bot: Bot, words: String, files: List<Picked> = emptyList()): SessionKey = sending(botStartDraft(server, bot)) {
    // Claude Code where the machine has it, else the first agent it can run, as the new-task picks fall back.
    val agents = agents(server).filter { it.available }
    val harness = agents.firstOrNull { it.harness == "claude_code" }?.harness ?: agents.firstOrNull()?.harness ?: "claude_code"
    val models = models(server, harness)
    val model = Picks.defaultModel[harness].orEmpty().let { want -> models.firstOrNull { it.id == want } ?: models.firstOrNull() }
    val going = trays.outgoing(server, words, files)
    val key = startOnce("bot ${bot.id}", server, (listOf(words) + going.paths).joinToString("\n"), kind = "chat") { id ->
        val reply = call(server, "send_msg", jsonOf(
            "sessionId" to id, "prompt" to words, "attachmentPaths" to going.paths,
            "harness" to harness, "model" to (model?.id ?: ""), "effort" to model?.let { Picks.usableEffort(it, null) },
            "permissionMode" to Picks.stanceFor(harness, "auto"), "fast" to false, "cwd" to bot.path,
            "branch" to null, "useWorktree" to false, "worktreeName" to null, "baseRef" to null, "isNewSession" to true,
            *sentFrom(),
        ))
        decodeOrNull<SessionItem>(reply["snapshot"])
    }
    wentOut(botStartDraft(server, bot), words, null, files)
    moveBox(botStartDraft(server, bot), key)
    key
}

/** The card `botId`'s server judged, as rows to draw; null where it is too old to judge or not connected. */
fun Store.judgedStalls(server: String, botId: String, tasks: List<SessionKey>, now: Long): List<Stall>? {
    if (serverState[server] != ConnState.Connected) return null
    val cards = botState.stallCards[server] ?: return null
    val card = cards[botId]
    val known = card?.judged.orEmpty().toSet()
    val listed = tasks.map { it.id }.toSet()
    val local = stalls(tasks.filter { it.id !in known }, now, listed)
    // A subtask waits on its task, never on the reader: what a server from before that rule still sends of one is left out.
    val parents = listed + known + card?.rows.orEmpty().map { it.item.sessionId }
    val judged = card?.rows.orEmpty().mapNotNull { r ->
        if (r.item.parentSessionId in parents) return@mapNotNull null
        val key = tasks.firstOrNull { it.id == r.item.sessionId } ?: items.keys.firstOrNull { it.id == r.item.sessionId }
        val own = key?.let { items[it] }
        if (key != null && own != null) {
            if (own.modified != r.item.modified || own.busy || isAsking(key)) null
            else Stall(key, own, r.pr, r.kind == "ready", r)
        } else {
            Stall(SessionKey(server, r.item.sessionId), r.item, r.pr, r.kind == "ready", r, held = false)
        }
    }
    // The server's rows hold their order; the phone's own go after them.
    return judged + local
}

/**
 * The phone's own judgement, for a server too old to send one. A subtask of a task in `listed`
 * waits on that task, never on the reader, so it draws no row.
 */
fun Store.stalls(tasks: List<SessionKey>, now: Long = System.currentTimeMillis(), listed: Set<String> = tasks.map { it.id }.toSet()): List<Stall> =
    tasks.mapNotNull { key ->
        val item = task(key) ?: return@mapNotNull null
        if (item.parentSessionId in listed) return@mapNotNull null
        // As last heard, not [Store.working]: a machine going down is no news that its task waits on the reader.
        if (item.busy || isAsking(key) || item.aside == true || !this.tasks[key].isNullOrEmpty() && serving[key].isNullOrEmpty()) return@mapNotNull null
        val touched = parseDate(item.modified) ?: return@mapNotNull null
        if (now - touched < STALL_AFTER_MS) return@mapNotNull null
        val pr = prMark(key, item)
        // A draft's red check is stale by design, so it waits on the reader like any draft.
        val status = pr?.let { if (it.isDraft && prStatus(it) == "checksFailing") "draft" else prStatus(it) }
        when (status) {
            "unknown", "checksRunning", "merged" -> null
            "ready" -> Stall(key, item, pr, true)
            // The task's to mend, through its bot: never the reader's card.
            "conflict", "checksFailing", "behind", "changesRequested" -> null
            else -> Stall(key, item, pr, false)
        }
    }.sortedBy { it.item.modified }

/** The bot frames: stall cards, and a bot row's preview once its turn ends. Called before the store's own handling. */
internal fun Store.botFrame(server: String, name: String, payload: JsonElement?) {
    when (name) {
        "live_state" -> {
            val list = payload["stalls"]
            if (list == null) botState.stallCards.remove(server)
            else botState.stallCards[server] = list.arr.mapNotNull { BotStalls.decode(it) }.associateBy { it.botId }
        }
        "routines_changed" -> botState.routinesRevision[server] = (botState.routinesRevision[server] ?: 0) + 1
        "library_changed" -> botState.libraryRevision[server] = (botState.libraryRevision[server] ?: 0) + 1
        "held_flags_changed" -> keepHeld(server, decodeList(payload["held"]))
        // Only from a server that judges stalls, whose `live_state` already said so.
        "bot_stalls_changed" -> BotStalls.decode(payload)?.let { card ->
            botState.stallCards[server] = botState.stallCards[server].orEmpty() + (card.botId to card)
        }
        "session_status" -> decodeOrNull<StatusEvent>(payload)?.let { s ->
            // A bot's row shows its newest reply, which only its server can read.
            if (s.status != "in_progress" && bot(SessionKey(server, s.sessionId)) != null) scope.launch { loadPreviews(server) }
        }
    }
}
