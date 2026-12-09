package com.yogesh.dray

import com.yogesh.dray.model.BotItem
import com.yogesh.dray.model.botItems
import com.yogesh.dray.model.buildTurns
import com.yogesh.dray.store.replyArg
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.OpenQuestion
import com.yogesh.dray.wire.QuestionsChanged
import com.yogesh.dray.wire.ReplyRef
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.wireJson
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** #1937's wire as the server writes it: `ReplyRef` on `user_message`, and questions.rs's shapes. */
class RepliesTest {
    private fun event(id: String, seq: Int, payload: String): AgentEvent = AgentEvent.decode(
        wireJson.parseToJsonElement("""{"id":"$id","sessionId":"s","seq":$seq,"harness":"claude_code","payload":$payload}"""),
    )!!

    private val asked = event("a1", 1, """{"type":"assistant_text","text":"Keep the cap, or stream?"}""")
    private val reply = event(
        "u1", 2,
        """{"type":"user_message","text":"Stream it","images":[],"issues":[],"cwd":null,""" +
            """"replyTo":{"eventId":"a1","text":"Keep the cap, or stream?","questionId":"q1"}}""",
    )

    @Test fun aUserMessageCarriesWhatItAnswers() {
        val items = botItems(listOf(asked, reply))
        val user = items.filterIsInstance<BotItem.User>().single()
        assertEquals(ReplyRef("a1", "Keep the cap, or stream?", questionId = "q1"), user.replyTo)
    }

    @Test fun aTurnsPromptQuotesAndItsAnswerKeepsItsId() {
        val done = event("t1", 3, """{"type":"turn_completed","status":"success","finalText":"Streaming."}""")
        val said = event("a2", 3, """{"type":"assistant_text","text":"Streaming."}""")
        val turns = buildTurns(listOf(reply, said, done), busy = false)
        assertEquals("a1", turns.last().prompt?.replyTo?.eventId)
        assertEquals("a2", turns.last().finalId)
    }

    @Test fun aMessageFromBeforeRepliesQuotesNothing() {
        val plain = event("u2", 4, """{"type":"user_message","text":"hi","images":[],"issues":[],"cwd":null}""")
        assertNull(botItems(listOf(plain)).filterIsInstance<BotItem.User>().single().replyTo)
    }

    /** serde reads `replyTo` camelCase; a task's row has no event, which goes out as nothing rather than null. */
    @Test fun aReplyGoesOutAsTheServerReadsIt() {
        val (key, value) = replyArg(ReplyRef(null, "Dark mode", taskId = "t9", need = "Pick one")).single()
        assertEquals("replyTo", key)
        assertEquals(setOf("text", "taskId", "need"), (value as JsonObject).keys)
        assertTrue(replyArg(null).isEmpty())
    }

    @Test fun questionsDecodeAsQuestionsRsWritesThem() {
        val changed = decodeOrNull<QuestionsChanged>(wireJson.parseToJsonElement(
            """{"sessionId":"s","questions":[{"id":"q1","sessionId":"s","text":"Cap or stream?","context":null,""" +
                """"eventId":"a1","requestId":null,"source":"filed","askedAt":"2026-12-09T08:41:48.82+00:00"}]}""",
        ))!!
        assertEquals(OpenQuestion("q1", "s", "Cap or stream?", eventId = "a1", askedAt = "2026-12-09T08:41:48.82+00:00"), changed.questions.single())
    }
}
