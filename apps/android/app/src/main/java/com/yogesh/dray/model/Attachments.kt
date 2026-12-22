package com.yogesh.dray.model

import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.str
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

// BotMore.swift's attachments, restated: the desktop's `sessionMedia` in `transcript.ts`. Keep the three in step.

/** One picture or recording in a bot's chat. [video] is a recording's path on the server. */
data class Attachment(val image: ImageRef?, val video: String?, val byYou: Boolean, val at: String?, val name: String) {
    val id: String get() = video ?: image?.path ?: image?.url ?: ""
}

/** A kept copy is named by its id, which says nothing on a row. */
private val archivedName = Regex("""^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}(-\d+)?\.\w+$""")

/** The desktop's `RECORD_STOP`: a call whose result names the recording it made. */
private val recordStop = Regex("""(?:^|[;&|(\n]|\s-\w*c\s+['"])\s*dray\s+(?:browser\s+record\s+stop|video\s+add)\b""")

private val AgentEvent.isMain: Boolean get() = subagent == null || subagent is kotlinx.serialization.json.JsonNull

/** Every string in a call's input, a list's included: each harness shapes a shell command its own way. */
private fun strings(input: JsonElement): List<String> = (input as? JsonObject)?.values.orEmpty().flatMap { v ->
    when (v) {
        is JsonArray -> v.mapNotNull { (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content }
        is JsonPrimitive -> listOfNotNull(v.takeIf { it.isString }?.content)
        else -> emptyList()
    }
}

/** A row's name: the file without its extension, as the desktop and the Library show it; a kept copy's id says "Image". */
private fun label(file: String?, video: Boolean): String {
    if (file.isNullOrEmpty() || archivedName.matches(file)) return if (video) "Recording" else "Image"
    return file.replace(Regex("(.)\\.[^.]+$"), "$1")
}

/**
 * The pictures and recordings in a page of events, newest first, each once. [named] holds events
 * read elsewhere whose calls may name the file a pictured result came from: a bot's chat is held
 * without its calls, and `list_attachments` sends a pictured result's call with it.
 */
fun attachments(events: List<AgentEvent>, named: List<AgentEvent> = emptyList()): List<Attachment> {
    val readFrom = mutableMapOf<String, String>()
    val stops = mutableSetOf<String>()
    for (e in named + events) {
        val p = e.payload as? Payload.ToolStarted ?: continue
        (p.input["file_path"].str ?: p.input["path"].str)?.substringAfterLast('/')?.let { readFrom[p.callId] = it }
        if (strings(p.input).any { recordStop.containsMatchIn(it) }) stops += p.callId
    }
    fun images(list: List<ImageRef>, byYou: Boolean, at: String?, from: String? = null) = list.map { ref ->
        val file = from ?: (ref.path ?: ref.url)?.takeUnless { it.startsWith("data:") }?.substringAfterLast('/')
        Attachment(ref, null, byYou, at, label(file, video = false))
    }
    fun videos(text: String, at: String?) = recordingPaths(text).map { Attachment(null, it, false, at, label(it.substringAfterLast('/'), video = true)) }

    val out = mutableListOf<Attachment>()
    for (e in events) {
        if (!e.isMain) continue
        when (val p = e.payload) {
            // A relayed send arrives as a user message too, but another session sent it.
            is Payload.UserMessage -> out += images(p.images, p.fromTitle == null && p.fromId == null && p.fromBot == null, e.ts)
            is Payload.ToolCompleted -> {
                out += images(p.result.images, false, e.ts, if (p.result.images.size == 1) readFrom[p.callId] else null)
                if (p.callId in stops) out += videos(p.result.text, e.ts)
            }
            is Payload.AssistantText -> out += videos(p.text, e.ts)
            else -> {}
        }
    }
    val seen = mutableSetOf<String>()
    return out.asReversed().filter { it.id.isNotEmpty() && seen.add(it.id) }
}

/** The list under a filter: `true` the reader's, `false` the agent's. The filter applies only where both sides are there. */
fun matching(list: List<Attachment>, byYou: Boolean?): List<Attachment> {
    if (byYou == null || !mixed(list)) return list
    return list.filter { it.byYou == byYou }
}

/** Both the reader's and the agent's are in it: the filters only show then, or they would sort the set into itself. */
fun mixed(list: List<Attachment>): Boolean = list.any { it.byYou } && list.any { !it.byYou }
