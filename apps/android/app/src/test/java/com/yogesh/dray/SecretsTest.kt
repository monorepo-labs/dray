package com.yogesh.dray

import com.yogesh.dray.model.SecretField
import com.yogesh.dray.model.cardAsks
import com.yogesh.dray.model.matchSecrets
import com.yogesh.dray.model.secretCard
import com.yogesh.dray.model.secretCardReady
import com.yogesh.dray.model.secretReply
import com.yogesh.dray.model.signInHost
import com.yogesh.dray.model.signInReply
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecretsTest {
    private val names = listOf("GITHUB_TOKEN", "NPM_TOKEN", "OPENAI_API_KEY", "GH_TOKEN")

    @Test fun emptySearchKeepsAll() = assertEquals(names, matchSecrets(names, "  "))

    @Test fun matchesPartCaseAside() {
        assertEquals(listOf("NPM_TOKEN"), matchSecrets(names, "npm"))
        assertEquals(listOf("OPENAI_API_KEY"), matchSecrets(names, "Api"))
    }

    @Test fun underscoreIsASpaceAndEveryWordCounts() {
        assertEquals(listOf("GITHUB_TOKEN"), matchSecrets(names, "github token"))
        assertEquals(listOf("GH_TOKEN"), matchSecrets(names, "gh_tok"))
        assertEquals(listOf("GITHUB_TOKEN", "NPM_TOKEN", "GH_TOKEN"), matchSecrets(names, "token"))
    }

    @Test fun nothingMatches() = assertEquals(emptyList<String>(), matchSecrets(names, "stripe"))

    private fun ask(id: String, name: String, group: String? = null, closest: String? = null): AgentEvent {
        val extra = (group?.let { ""","group":"$it"""" } ?: "") + (closest?.let { ""","closest":"$it","savedNames":["$it"]""" } ?: "")
        return AgentEvent.decode(wireJson.parseToJsonElement(
            """{"id":"e$id","sessionId":"s","payload":{"type":"secret_requested","requestId":"$id","name":"$name","reason":"r"$extra}}""",
        ))!!
    }

    private fun request(e: AgentEvent) = (e.payload as Payload.SecretRequested).request

    @Test fun aGroupDrawsOneCardWhereItsFirstAskStands() {
        val alone = ask("r0", "SOLO")
        val a = ask("r1", "A", group = "g")
        val b = ask("r2", "B", group = "g")
        val asks = listOf(alone, a, b)
        assertEquals("g", request(a).group)
        assertEquals(listOf("SOLO"), secretCard(asks, request(alone)).map { it.name })
        assertEquals(listOf("A", "B"), secretCard(asks, request(a)).map { it.name })
        assertEquals(emptyList<String>(), secretCard(asks, request(b)).map { it.name })
        assertEquals(listOf(alone, a), cardAsks(asks))
        // The first taken back, the next one holds the card.
        assertEquals(listOf("B"), secretCard(listOf(b), request(b)).map { it.name })
    }

    @Test fun eachRowAnswersItsOwnWay() {
        val pasted = SecretField(pasting = true, pick = "A", value = " v1 ", keep = false, auto = true)
        assertEquals(mapOf("requestId" to "r1", "value" to "v1", "keep" to true, "always" to true), secretReply("r1", pasted))
        val saved = SecretField(pasting = false, pick = "GITHUB_TOKEN")
        assertEquals(mapOf("requestId" to "r2", "useSaved" to true, "always" to false, "from" to "GITHUB_TOKEN"), secretReply("r2", saved))
        // A declined row, and every row when the card is declined, is the id alone.
        assertEquals(mapOf("requestId" to "r3"), secretReply("r3", pasted.copy(declined = true)))
        assertEquals(mapOf("requestId" to "r2"), secretReply("r2", saved, declineAll = true))
    }

    @Test fun shareWaitsOnEveryPastedRowNotDeclined() {
        val empty = SecretField(pasting = true, pick = "A")
        val filled = empty.copy(value = "x")
        val saved = SecretField(pasting = false, pick = "B")
        assertFalse(secretCardReady(listOf(filled, empty)))
        assertTrue(secretCardReady(listOf(filled, empty.copy(declined = true), saved)))
        assertFalse(secretCardReady(listOf(empty.copy(declined = true), saved.copy(declined = true))))
    }

    @Test fun aFreshRowOpensOnUseSavedWhereOneComesClose() {
        assertTrue(SecretField.fresh(request(ask("r1", "A"))).pasting)
        val close = SecretField.fresh(request(ask("r2", "GH_TOKEN", closest = "GITHUB_TOKEN")))
        assertFalse(close.pasting)
        assertEquals("GITHUB_TOKEN", close.pick)
    }

    private fun event(payload: String) = AgentEvent.decode(wireJson.parseToJsonElement("""{"id":"e","sessionId":"s","payload":$payload}"""))!!.payload

    @Test fun aSignInCardReadsEachKind() {
        val code = event("""{"type":"secret_requested","requestId":"r1","name":"GITHUB_SIGNIN","reason":"r","url":"https://github.com/login/device","signIn":{"service":"GitHub","code":"2F14-494A"}}""")
        val signIn = (code as Payload.SecretRequested).request.signIn!!
        assertEquals("GitHub", signIn.service)
        assertEquals("2F14-494A", signIn.code)
        assertFalse(signIn.paste)
        val paste = event("""{"type":"secret_requested","requestId":"r2","name":"CLAUDE_SIGNIN","url":"https://claude.ai/oauth","signIn":{"service":"Claude","paste":true}}""")
        assertTrue((paste as Payload.SecretRequested).request.signIn!!.paste)
        // A secret card carries none.
        assertNull(request(ask("r3", "A")).signIn)
    }

    @Test fun aSignInLineDrawsEveryOutcome() {
        fun answered(outcome: String) =
            (event("""{"type":"secret_answered","requestId":"r","name":"GITHUB_SIGNIN","outcome":"$outcome","signIn":"GitHub"}""") as Payload.SecretAnswered).answer
        assertEquals("GitHub", answered("signed_in").signIn)
        assertTrue(answered("signed_in").draws && answered("saved").draws && answered("declined").draws)
        assertFalse(answered("withdrawn").draws)
    }

    @Test fun aSignInAnswersDoneCodeOrDecline() {
        assertEquals(mapOf("requestId" to "r", "done" to true), signInReply("r", done = true))
        assertEquals(mapOf("requestId" to "r", "value" to "abc"), signInReply("r", done = false, code = " abc "))
        assertEquals(mapOf("requestId" to "r"), signInReply("r", done = false))
    }

    @Test fun aSignInButtonNamesTheHost() {
        assertEquals("github.com", signInHost("https://www.github.com/login/device"))
        assertEquals("claude.ai", signInHost("https://claude.ai/oauth/authorize?x=1&y=2"))
        assertEquals("not a url", signInHost("not a url"))
    }
}
