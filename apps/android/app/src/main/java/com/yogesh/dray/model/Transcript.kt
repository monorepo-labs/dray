package com.yogesh.dray.model

import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.SecretAnswer
import com.yogesh.dray.wire.ToolResult
import com.yogesh.dray.wire.isCut
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/**
 * A session's events as held: deduped by id, since a subagent restarts `seq`. Compared by
 * identity, not content: every change makes a new one, and a deep compare per redraw is a long log's cost.
 */
class Transcript(
    val events: List<AgentEvent> = emptyList(),
    val ids: Set<String> = emptySet(),
    val olderBefore: Int? = null,
) {
    fun copy(events: List<AgentEvent> = this.events, ids: Set<String> = this.ids, olderBefore: Int? = this.olderBefore) =
        Transcript(events, ids, olderBefore)

    val beginsInside: Boolean get() = beginsInside(events, olderBefore)

    fun plus(e: AgentEvent): Transcript = if (e.id in ids) this else copy(events = events + e, ids = ids + e.id)

    companion object {
        fun of(events: List<AgentEvent>, olderBefore: Int?): Transcript {
            val seen = LinkedHashMap<String, AgentEvent>()
            for (e in events) seen.putIfAbsent(e.id, e)
            return Transcript(seen.values.toList(), seen.keys, olderBefore)
        }
    }
}

/** A prompt of the chat's own that began a turn, not one typed into a running turn. */
private val AgentEvent.opensTurn: Boolean get() = mainThread && (payload as? Payload.UserMessage)?.queued == false

/**
 * Whether a read begins inside a turn, one too long to come at once (#2788): what the turn did can't
 * be told until the rest is here. A server from before `part` always opens on a prompt.
 */
fun beginsInside(events: List<AgentEvent>, olderBefore: Int?): Boolean =
    olderBefore != null && events.firstOrNull()?.opensTurn == false

enum class ToolState { Pending, Done, Failed }

data class ToolCall(
    val id: String,
    val name: String,
    val toolType: String,
    val input: JsonElement,
    val title: String?,
    val output: String?,
    val state: ToolState,
    val images: List<ImageRef> = emptyList(),
    /** The harness's id for the call, which a subagent's events name it by. */
    val callId: String? = null,
    /** Its input or output was cut by the server; the store reads it whole. */
    val cut: Boolean = false,
) {
    /** What the row names beside its verb — the desktop's `toolSummary`. */
    val summary: String? get() = title ?: toolSummary(name, toolType, input)
}

/** One drawn line of a turn's work. */
sealed interface Item {
    val id: String

    data class Text(override val id: String, val text: String) : Item
    data class Tool(val call: ToolCall) : Item { override val id get() = call.id }
    /** Consecutive calls to one tool, behind one row. */
    data class Group(override val id: String, val name: String, val calls: List<ToolCall>, val targets: Int, val target: String?) : Item
    /** A prompt typed into the running turn: the reader's own words, kept on screen through a collapse. */
    data class Prompt(override val id: String, val text: String, val from: String?, val images: List<ImageRef>, val replyTo: ReplyRef? = null, val lines: Int = PROMPT_LINES) : Item
    data class Failure(override val id: String, val text: String) : Item
    /**
     * Where a secret went: a closed card, or a task's ask its bot's chat on another machine draws
     * (`askedName`, and `askedSignIn` naming the service where it asked to sign in). Never folded
     * behind tool calls, so it is drawn beside a stretch, not inside it.
     */
    data class Secret(override val id: String, val answer: SecretAnswer?, val askedName: String? = null, val askedSignIn: String? = null) : Item

    /** Moves whenever the row grows: a group keeps its first call's id but gains calls. */
    val newestId: String get() = if (this is Group) calls.lastOrNull()?.id ?: id else id
}

/** What a fold is known by: every event in it, since the rest of a part landing gives its turn a new id and its calls new groups. */
fun foldIds(items: List<Item>): List<String> = items.flatMap { if (it is Item.Group) it.calls.map(ToolCall::id) else listOf(it.id) }

/** `replyTo`: what it answers, quoted at the top of its bubble. */
data class TurnPrompt(val text: String, val from: String?, val images: List<ImageRef>, val replyTo: ReplyRef? = null, val lines: Int = PROMPT_LINES)

/** A user prompt to the `turn_completed` that closes it. */
data class Turn(
    val id: String,
    val prompt: TurnPrompt? = null,
    val work: List<Item> = emptyList(),
    val completed: Boolean = false,
    /** The red row a failed turn closes on. */
    val failure: String? = null,
    /** The turn's last message, which a collapsed turn keeps on screen. */
    val finalText: String? = null,
    /** `finalText` was the last row of `work` and is dropped from it, so it draws in the same place folded or not. */
    val finalLifted: Boolean = false,
    /** The event `finalText` came from, which a reply quotes and a quote jumps back to. */
    val finalId: String? = null,
    /** Only the newest part of it is here, so nothing may count its work or read as all of it. */
    val part: Boolean = false,
) {
    val running: Boolean get() = !completed
    /** Rows a collapse would hide: queued prompts and secret lines stay on screen. */
    val rows: Int get() = work.count { it !is Item.Prompt && it !is Item.Secret }

    /** Stretches between queued prompts, each folding on its own so a prompt stays where it was typed. */
    val segments: List<Segment>
        get() {
            val out = mutableListOf<Segment>()
            var items = mutableListOf<Item>()
            var cards = mutableListOf<Item.Secret>()
            for (item in work) {
                when (item) {
                    is Item.Prompt -> {
                        out += Segment(items, item, cards)
                        items = mutableListOf()
                        cards = mutableListOf()
                    }
                    is Item.Secret -> cards += item
                    else -> items += item
                }
            }
            out += Segment(items, null, cards)
            return out
        }

    /** Every picture in the turn, in reading order: what the viewer pages through. */
    val gallery: List<Shot>
        get() {
            fun attached(images: List<ImageRef>) = images.map { Shot(it, "Attached", fileName(it)) }
            fun calls(calls: List<ToolCall>) = calls.flatMap { c -> c.images.map { Shot(it, toolLabel(c.name, false), c.summary) } }
            fun shown(text: String) = messageShots(text)
            val out = attached(prompt?.images.orEmpty()).toMutableList()
            for (item in work) when (item) {
                is Item.Tool -> out += calls(listOf(item.call))
                is Item.Group -> out += calls(item.calls)
                is Item.Prompt -> out += attached(item.images)
                is Item.Text -> out += shown(item.text)
                is Item.Failure, is Item.Secret -> {}
            }
            if (finalLifted && finalText != null) out += shown(finalText)
            // One page per picture: a tap finds it by ref, so a repeat would open on the first.
            val seen = mutableSetOf<ImageRef>()
            return out.filter { seen.add(it.ref) }
        }
}

/** `cards`: the stretch's secret lines, drawn after it whether it is folded or not. */
data class Segment(val items: List<Item>, val prompt: Item.Prompt?, val cards: List<Item.Secret> = emptyList())

/** One picture in a turn's gallery, and the line naming where it came from: "Read /tmp/hero.png". */
data class Shot(val ref: ImageRef, val verb: String, val target: String?, /** On this phone, not yet sent. */ val local: java.io.File? = null)

/** The pictures one message draws, in the order `MarkdownText` draws them: markdown image blocks, then paths it names. */
fun messageShots(text: String): List<Shot> {
    val blocks = markdownBlocks(text).mapNotNull { b ->
        (b as? MdBlock.Image)?.let { val ref = ImageRef(url = it.url); Shot(ref, "Image", it.alt.ifEmpty { fileName(ref) }) }
    }
    val named = imagePaths(text).map { val ref = ImageRef(path = it); Shot(ref, "Image", fileName(ref)) }
    return blocks + named
}

private fun fileName(ref: ImageRef): String? {
    // A `data:` URL has no name, only bytes.
    val s = ref.path ?: ref.url ?: return null
    return if (s.startsWith("data:")) null else s.split('/').lastOrNull { it.isNotEmpty() }
}

/** The pictures tools handed back in a folded stretch, drawn under its summary line so a fold never hides them. */
fun foldedImages(items: List<Item>): List<ImageRef> = items.flatMap {
    when (it) {
        is Item.Tool -> it.call.images
        is Item.Group -> it.calls.flatMap { c -> c.images }
        else -> emptyList()
    }
}

fun plural(n: Int, word: String) = "$n $word${if (n == 1) "" else "s"}"

/** "3 tool calls · 1 message", the desktop's summary line; "Tool calls · messages" where only some may be here to be `counted`. */
fun summaryLabel(items: List<Item>, counted: Boolean = true): String {
    var calls = 0
    var messages = 0
    for (item in items) when (item) {
        is Item.Tool -> calls++
        is Item.Group -> calls += item.calls.size
        is Item.Text -> messages++
        else -> {}
    }
    if (!counted) return listOfNotNull("tool calls".takeIf { calls > 0 }, "messages".takeIf { messages > 0 })
        .joinToString(" · ").ifEmpty { "steps" }.replaceFirstChar(Char::uppercase)
    val parts = buildList {
        if (calls > 0) add(plural(calls, "tool call"))
        if (messages > 0) add(plural(messages, "message"))
    }
    return if (parts.isEmpty()) plural(items.size, "step") else parts.joinToString(" · ")
}

/**
 * The desktop's `buildTranscript`, cut down to what the phone draws: subagents' own events are
 * skipped, a call joins its result on `callId` and is pending only while the session is busy,
 * and runs of one tool group. `inside`: the events begin inside a turn, whose first run of calls
 * is then drawn call by call, since a group would count only the ones here.
 */
fun buildTurns(events: List<AgentEvent>, busy: Boolean, inside: Boolean = false): List<Turn> {
    val main = events.filter { it.subagent == null || it.subagent == JsonNull }
    val results = HashMap<String, ToolResult>()
    for (e in main) (e.payload as? Payload.ToolCompleted)?.let { results[it.callId] = it.result }
    // A prompt abandons every call still open before it: no result is coming.
    val abandoned = HashSet<String>()
    val open = mutableListOf<String>()
    for (e in main) when (val p = e.payload) {
        is Payload.ToolStarted -> if (results[p.callId] == null) open += p.callId
        is Payload.UserMessage -> if (!p.queued) { abandoned += open; open.clear() }
        else -> {}
    }

    val turns = mutableListOf<Turn>()
    var current: Turn? = null
    val calls = mutableListOf<ToolCall>()
    // Secret lines landing inside a run of calls, held so the run stays one group; they follow it.
    val held = mutableListOf<Item.Secret>()

    fun append(item: Item) { current = current?.let { it.copy(work = it.work + item) } }

    fun flushCalls() {
        if (calls.isEmpty()) return
        val cut = inside && turns.isEmpty() && current?.work.orEmpty().all { it is Item.Secret }
        if (cut) {
            calls.forEach { append(Item.Tool(it)) }
        } else if (calls.size >= 2) {
            val names = calls.map { it.summary ?: "\u0000${it.id}" }
            val distinct = names.toSet()
            val only = if (distinct.size == 1) calls[0].summary else null
            append(Item.Group("group-${calls[0].id}", calls[0].name, calls.toList(), distinct.size, only))
        } else {
            append(Item.Tool(calls[0]))
        }
        calls.clear()
        held.forEach(::append)
        held.clear()
    }

    fun secret(item: Item.Secret) { if (calls.isEmpty()) append(item) else held += item }

    fun close() {
        flushCalls()
        var turn = current ?: return
        current = null
        // Secret lines sit outside the folds, so the turn's last row is read past them.
        val last = turn.work.lastOrNull { it !is Item.Secret }
        if (turn.failure != null && last is Item.Text && last.text.trim() == turn.failure!!.trim()) {
            // The harness says a failure twice; the red row wins.
            turn = turn.copy(work = turn.work - last)
        }
        val tail = turn.work.lastOrNull { it !is Item.Secret }
        if (turn.completed && tail is Item.Text) {
            turn = turn.copy(finalText = tail.text, finalLifted = true, finalId = tail.id, work = turn.work - tail)
        } else if (turn.completed) {
            // Cut short with a call after its last message: that message still ends the fold.
            turn.work.lastOrNull { it is Item.Text }?.let { turn = turn.copy(finalText = (it as Item.Text).text, finalId = it.id) }
        }
        turns += turn
    }

    fun ensureTurn(e: AgentEvent) { if (current == null) current = Turn("head-${e.id}") }

    for (e in main) {
        when (val p = e.payload) {
            is Payload.UserMessage -> {
                val shown = stripSender(p.text, p.fromTitle, p.fromId, p.fromBot != null)
                val lines = clampLines(p.fromId, p.fromRoutine)
                if (p.kickoff && p.queued && current != null) {
                    // Dray's own prompt typed into a running turn — an answered secret's path — draws nothing.
                } else if (p.queued && current != null) {
                    flushCalls()
                    append(Item.Prompt(e.id, shown, p.fromTitle, p.images, p.replyTo, lines))
                } else if (p.kickoff && current?.let { it.prompt == null && it.work.isNotEmpty() && it.work.all { w -> w is Item.Secret } } == true) {
                    // The answered card's own prompt: the turn its line opened carries on.
                } else {
                    close()
                    // Dray's own prompt — a secret's path, a review — draws no bubble, as on the desktop.
                    current = Turn(e.id, if (p.kickoff) null else TurnPrompt(shown, p.fromTitle, p.images, p.replyTo, lines))
                }
            }
            is Payload.SecretAnswered -> if (p.answer.draws) {
                ensureTurn(e)
                secret(Item.Secret(e.id, p.answer))
            }
            is Payload.SecretRequested -> if (p.request.bot) {
                ensureTurn(e)
                secret(Item.Secret(e.id, null, p.request.name, p.request.signIn?.service))
            }
            is Payload.AssistantText -> if (p.text.isNotBlank()) {
                ensureTurn(e)
                flushCalls()
                append(Item.Text(e.id, p.text))
            }
            is Payload.ToolStarted -> {
                ensureTurn(e)
                val r = results[p.callId]
                val state = when {
                    r != null -> if (r.isError) ToolState.Failed else ToolState.Done
                    busy && p.callId !in abandoned -> ToolState.Pending
                    else -> ToolState.Done
                }
                val call = ToolCall(
                    e.id, p.name, p.toolType, p.input, p.title, r?.text, state, r?.images.orEmpty(), p.callId,
                    isCut(p.input) || r?.cut == true,
                )
                // A delegated run keeps its own row, and so does a call carrying a picture: a closed group would hide it.
                val alone = p.toolType == "subagent_spawn" || call.images.isNotEmpty()
                val last = calls.lastOrNull()
                if (last != null && (last.name != p.name || alone)) flushCalls()
                calls += call
                if (alone) flushCalls()
            }
            is Payload.Error -> {
                ensureTurn(e)
                flushCalls()
                append(Item.Failure(e.id, p.message))
            }
            is Payload.TurnCompleted -> {
                ensureTurn(e)
                var t = current!!.copy(completed = true)
                if (p.failed) {
                    // Empty as well as absent: a harness can send a failed turn's sentence as "".
                    val said = p.finalText?.trim().orEmpty()
                    t = t.copy(failure = said.ifEmpty { "Turn failed" })
                }
                current = t
                close()
            }
            else -> {}
        }
    }
    close()
    if (inside && turns.isNotEmpty()) turns[0] = turns[0].copy(part = true)
    return turns
}

/**
 * Desktop's three (#2157): the reader already knows what they wrote, so three lines are enough to
 * say which message it was, and a long prompt no longer buries the answer it asked for.
 */
const val PROMPT_LINES = 3

/**
 * Lines a bubble shows before "Show more", as desktop's `clampLines`: one for a message another
 * agent sent, which is read through the reply it prompts. A routine is the reader's own prompt on
 * a clock, so it keeps the reader's clamp.
 */
fun clampLines(fromId: String?, routine: Boolean): Int = if (fromId != null && !routine) 1 else PROMPT_LINES

/**
 * A relayed prompt opens with a line for the receiving agent; the bubble names the sender
 * instead. Rebuilt as `relay.ts` does up to the sender's id, then read to the line's end.
 */
fun stripSender(text: String, title: String?, id: String?, bot: Boolean = false): String {
    if (title == null || id == null) return text
    val who = "the Dray ${if (bot) "bot" else "session"} \"$title\" ($id)"
    for (opening in listOf("[message from $who", "[reply from $who")) {
        if (!text.startsWith(opening)) continue
        val rest = text.substring(opening.length)
        val known = listOf("]\n\n", " on ", "; ", " to your question").any { rest.startsWith(it) }
        val end = rest.indexOf("]\n\n")
        if (!known || end < 0) return text
        return rest.substring(end + 3)
    }
    return text
}
