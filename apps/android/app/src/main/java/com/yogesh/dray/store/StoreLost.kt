package com.yogesh.dray.store

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yogesh.dray.model.Outgoing
import com.yogesh.dray.model.outgoing
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.Queued
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.Snapshot
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import java.util.UUID
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Calls whose answer the link took with it: the server may have done them all the same. Store.swift's `unsure` and `takenBack`.

/** A message sent to `to`, while nothing has said it landed or was refused. */
class LostSend internal constructor(
    internal val to: SessionKey, private val going: Outgoing, internal val replyTo: ReplyRef?, internal val files: List<Picked> = emptyList(),
    /** The events there before it. */
    private val held: Set<String> = emptySet(),
    /** How many prompts of these same words already waited there. */
    private val waiting: Int = 0,
    /** Runs while the server may still be working on it: a cut link stops nothing there. */
    internal val landing: Job,
) {
    val text: String get() = going.text
    private val heard = mutableSetOf<String>()

    /** The words were seen in `to`, waiting or in its log, since the send went out. */
    internal var seen = false
        private set

    /** Seen after the send had failed: what said it failed is no longer true. */
    var landed by mutableStateOf(false)
        internal set

    internal fun hear(events: List<AgentEvent>, queued: List<Queued>) {
        since(events, held).forEach { (id, said) -> if (going.isLogged(said)) heard += id }
        if (heard.size + queued.count(going::isQueued) > waiting) seen = true
    }
}

/** The prompts waiting as `count` take-backs lost their answers, and the events held then. */
internal class TakenBack(val held: Set<String>) {
    val waiting = linkedMapOf<String, Queued>()
    var count = 0
}

/** A start meant to make `key`, while nothing has said it did or was refused. `landing` as on [LostSend]. */
internal class LostStart(val key: SessionKey, val landing: Job)

/** What the store remembers of calls whose answer was lost. */
class LostCalls {
    /** By the chat whose box the words came from: an agent switch sends to another. */
    internal val sends = mutableMapOf<SessionKey, LostSend>()
    internal val takenBack = mutableMapOf<SessionKey, TakenBack>()
    /** By the page they were started from, then by what was asked, until one there goes through. */
    internal val starts = mutableMapOf<String, MutableMap<String, LostStart>>()
    /** How long after it went out a message may still be on its way to the log. */
    internal var messageLandsMs = 5_000L
    /** The same for a start and the list, past the 20s git.rs gives a fetch of the default branch, and the 60s it gives any other. */
    internal var startLandsMs = 30_000L
    internal var branchLandsMs = 75_000L
}

/** The messages after the last event held, by event id. */
private fun since(events: List<AgentEvent>, held: Set<String>): List<Pair<String, Payload.UserMessage>> =
    events.drop(events.indexOfLast { it.id in held } + 1).mapNotNull { e -> (e.payload as? Payload.UserMessage)?.let { e.id to it } }

/** The send of these words from `key` that nothing has settled, for a line that says it failed. */
fun Store.lostSend(key: SessionKey, text: String): LostSend? = lostCalls.sends[key]?.takeIf { it.text == text }

/**
 * Looks for lost sends in what `chat` now holds, and empties the box of each that landed. One still
 * being answered keeps its box: a refused prompt can be logged too.
 */
internal fun Store.settleSends(chat: SessionKey, live: AgentEvent? = null) {
    val events = transcripts[chat]?.events.orEmpty().let { if (live == null) it else it + live }
    for ((key, send) in lostCalls.sends.filterValues { it.to == chat }) {
        send.hear(events, queued[chat].orEmpty())
        // The page moves to a switched bot's new chat once that is listed, and the words with it.
        if (!send.seen || key in sending || chat !in items) continue
        lostCalls.sends.remove(key)
        send.landed = true
        wentOut(key, send.text, send.replyTo, send.files)
        if (key != chat) moveBox(key, chat)
    }
}

/** What is left in a box whose page gives way to `to`, a chat its message started. */
internal fun Store.moveBox(from: SessionKey, to: SessionKey) {
    drafts.remove(from)?.let { putBack(to, it) }
    if (trays[from].isNotEmpty()) trays.move(from, to)
}

/** Puts back the words of each lost take-back that worked: neither waiting nor sent, they are nowhere else. */
internal fun Store.settleTakenBack(key: SessionKey) {
    val t = lostCalls.takenBack.remove(key) ?: return
    val sent = since(transcripts[key]?.events.orEmpty(), t.held).map { it.second }.toMutableList()
    val gone = t.waiting.values.filter { q ->
        val was = outgoing(q)
        queued[key].orEmpty().none { it.id == q.id } && sent.firstOrNull(was::isLogged)?.let(sent::remove) != true
    }
    gone.takeLast(t.count).forEach { putBack(key, it.text, it.attachmentPaths) }
}

/** Adds words to a reply's box, under whatever is typed there, and the files that went with them. */
internal fun Store.putBack(key: SessionKey, text: String, paths: List<String> = emptyList()) {
    if (paths.isNotEmpty()) trays.putBack(key, paths)
    if (text.isBlank()) return
    val before = drafts[key].orEmpty()
    drafts[key] = if (before.isBlank()) text else "$before\n$text"
}

/**
 * The session the last start of `what` from `page` made, where its answer was lost. Its entry alone proves nothing, written before the agent starts: only its log does.
 */
internal suspend fun Store.startedBefore(page: String, what: String, kind: String = "task"): SessionKey? {
    val last = lostCalls.starts[page]?.get(what)?.takeIf { serverState[it.key.server] == ConnState.Connected } ?: return null
    val args = jsonOf("sessionId" to last.key.id, "turns" to 1, "lite" to true)
    while (true) {
        val landing = last.landing.isActive
        val read = call(last.key.server, "get_session_by_id", args)
        val made = decodeOrNull<SessionItem>(read)
        if (made != null && Snapshot.decode(read)?.events.orEmpty().any { it.payload is Payload.UserMessage }) {
            lostCalls.starts.remove(page)
            created(last.key.server, made)
            return last.key
        }
        if (!landing) return if (made?.busy == true) throw DrayError("The $kind is still starting. Try again in a moment.") else null
        delay(1_000)
    }
}

/** Starts a session with `send`, given its id, and remembers it until something says how it went. `branch` where the server fetches one for it. */
internal suspend fun Store.startNew(
    page: String, server: String, what: String, branch: Boolean = false, send: suspend (String) -> SessionItem?,
): SessionKey {
    val key = SessionKey(server, UUID.randomUUID().toString().lowercase())
    lostCalls.starts.getOrPut(page) { mutableMapOf() }[what] = LostStart(key, scope.launch { delay(if (branch) lostCalls.branchLandsMs else lostCalls.startLandsMs) })
    val made = try {
        send(key.id)
    } catch (e: DrayError) {
        if (e.answered) lostCalls.starts[page]?.remove(what)
        throw e
    }
    lostCalls.starts.remove(page)
    made?.let { created(server, it) }
    return key
}

/** Starts a session, bar where the same start before it lost its answer and landed: that one is opened. */
suspend fun Store.startOnce(
    page: String, server: String, what: String, kind: String = "task", branch: Boolean = false, send: suspend (String) -> SessionItem?,
): SessionKey = startedBefore(page, what, kind) ?: startNew(page, server, what, branch, send)
