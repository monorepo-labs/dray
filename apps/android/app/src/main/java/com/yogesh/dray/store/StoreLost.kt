package com.yogesh.dray.store

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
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

// Calls whose answer the link took with it: the server may have done them all the same. Store.swift's `unsure` and `takenBack`.

/** A message sent to `to`, while nothing has said it landed or was refused. */
class LostSend internal constructor(
    internal val to: SessionKey, val text: String, internal val replyTo: ReplyRef?,
    /** The events there before it. */
    private val held: Set<String> = emptySet(),
    /** How many prompts of these same words already waited there. */
    private val waiting: Int = 0,
) {
    private val heard = mutableSetOf<String>()

    /** The words were seen in `to`, waiting or in its log, since the send went out. */
    internal var seen = false
        private set

    /** Seen after the send had failed: what said it failed is no longer true. */
    var landed by mutableStateOf(false)
        internal set

    internal fun hear(events: List<AgentEvent>, queued: List<Queued>) {
        since(events, held).forEach { (id, words) -> if (words == text) heard += id }
        if (heard.size + queued.count { it.text == text } > waiting) seen = true
    }
}

/** The prompts waiting as `count` take-backs lost their answers, and the events held then. */
internal class TakenBack(val held: Set<String>) {
    val waiting = linkedMapOf<String, Queued>()
    var count = 0
}

/** What the store remembers of calls whose answer was lost. */
class LostCalls {
    /** By the chat whose box the words came from: an agent switch sends to another. */
    internal val sends = mutableMapOf<SessionKey, LostSend>()
    internal val takenBack = mutableMapOf<SessionKey, TakenBack>()
    /** By the page it was started from: the session it was to make, and what was asked. */
    internal val starts = mutableMapOf<String, Pair<SessionKey, String>>()
}

/** The messages after the last event held, by event id. */
private fun since(events: List<AgentEvent>, held: Set<String>): List<Pair<String, String>> =
    events.drop(events.indexOfLast { it.id in held } + 1).mapNotNull { e -> (e.payload as? Payload.UserMessage)?.let { e.id to it.text } }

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
        wentOut(key, send.text, send.replyTo)
        if (key != chat) drafts.remove(key)?.let { putBack(chat, it) }
    }
}

/** Puts back the words of each lost take-back that worked: neither waiting nor sent, they are nowhere else. */
internal fun Store.settleTakenBack(key: SessionKey) {
    val t = lostCalls.takenBack.remove(key) ?: return
    val sent = since(transcripts[key]?.events.orEmpty(), t.held).map { it.second }.toMutableList()
    val gone = t.waiting.values.filter { q -> queued[key].orEmpty().none { it.id == q.id } && !sent.remove(q.text) }
    gone.takeLast(t.count).forEach { putBack(key, it.text) }
}

/** Adds words to a reply's box, under whatever is typed there. */
internal fun Store.putBack(key: SessionKey, text: String) {
    val before = drafts[key].orEmpty()
    drafts[key] = if (before.isBlank()) text else "$before\n$text"
}

/**
 * The session a start whose answer was lost made, where its words landed there. Its entry alone
 * proves nothing, written before the agent starts: only its log does.
 */
internal suspend fun Store.landed(key: SessionKey, kind: String = "task"): SessionItem? {
    val made = decodeOrNull<SessionItem>(call(key.server, "get_session_by_id", jsonOf("sessionId" to key.id, "turns" to 0))) ?: return null
    val log = Snapshot.decode(call(key.server, "get_session_by_id", jsonOf("sessionId" to key.id, "turns" to 1, "lite" to true)))
    if (log?.events.orEmpty().any { it.payload is Payload.UserMessage }) return made
    if (made.busy) throw DrayError("The $kind is still starting. Try again in a moment.")
    return null
}

/** The session the last start from `page` made, where that asked for the same thing and its answer was lost. */
internal suspend fun Store.startedBefore(page: String, what: String, kind: String = "task"): SessionKey? {
    val (key, asked) = lostCalls.starts[page] ?: return null
    if (asked != what || serverState[key.server] != ConnState.Connected) return null
    val made = landed(key, kind) ?: return null
    lostCalls.starts.remove(page)
    created(key.server, made)
    return key
}

/** Starts a session with `send`, given its id, and remembers it until something says how it went. */
internal suspend fun Store.startNew(page: String, server: String, what: String, send: suspend (String) -> SessionItem?): SessionKey {
    val key = SessionKey(server, UUID.randomUUID().toString().lowercase())
    lostCalls.starts[page] = key to what
    val made = try {
        send(key.id)
    } catch (e: DrayError) {
        if (e.answered) lostCalls.starts.remove(page)
        throw e
    }
    lostCalls.starts.remove(page)
    made?.let { created(server, it) }
    return key
}

/** Starts a session, bar where the same start before it lost its answer and landed: that one is opened. */
suspend fun Store.startOnce(
    page: String, server: String, what: String, kind: String = "task", send: suspend (String) -> SessionItem?,
): SessionKey = startedBefore(page, what, kind) ?: startNew(page, server, what, send)
