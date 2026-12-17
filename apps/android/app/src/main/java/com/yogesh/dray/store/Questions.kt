package com.yogesh.dray.store

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.wire.OpenQuestion
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.QuestionsChanged
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.wireJson
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement

// Replies and open questions (#1937), the desktop's questions.ts and replyTarget.ts. A server keeps
// the questions in its own file, so every answer from it replaces what is held: nothing merges.

/** `send_msg`'s `replyTo`, or nothing: no argument is what a server from before #1937 expects anyway. */
fun replyArg(reply: ReplyRef?): Array<Pair<String, Any?>> =
    if (reply == null) emptyArray() else arrayOf("replyTo" to wireJson.encodeToJsonElement(ReplyRef.serializer(), reply))

/** The question frames. A `live_state` with no `questions` is a server from before #1937, which keeps none. */
internal fun Store.questionFrame(server: String, name: String, payload: JsonElement?) {
    when (name) {
        "live_state" -> {
            val held = decodeList<OpenQuestion>(payload["questions"]).groupBy { SessionKey(server, it.sessionId) }
            questions.keys.filter { it.server == server && it !in held }.forEach { questions.remove(it) }
            questions.putAll(held)
        }
        "questions_changed" -> decodeOrNull<QuestionsChanged>(payload)?.let { c ->
            val key = SessionKey(server, c.sessionId)
            if (c.questions.isEmpty()) questions.remove(key) else questions[key] = c.questions
        }
    }
}

/**
 * The card's questions across `sessions`, newest first. One a harness's question card still holds
 * waits while that card is up, since the card answers it.
 */
fun Store.cardQuestions(sessions: List<SessionKey>): List<OpenQuestion> =
    sessions.flatMap { key ->
        val carded = asks[key].orEmpty().any { it.payload is Payload.QuestionsAsked }
        questions[key].orEmpty().filter { q -> q.requestId == null || !carded }
    }.sortedByDescending { it.askedAt }

/** Takes `q` off every device's card for good, on the server that keeps it. Gone here at once. */
fun Store.dismissQuestion(server: String, q: OpenQuestion) {
    val key = SessionKey(server, q.sessionId)
    questions[key]?.let { held ->
        val left = held.filter { it.id != q.id }
        if (left.isEmpty()) questions.remove(key) else questions[key] = left
    }
    scope.launch {
        runCatching { call(server, "dismiss_question", jsonOf("sessionId" to q.sessionId, "id" to q.id)) }
            .onFailure { lastError = it.message }
    }
}
