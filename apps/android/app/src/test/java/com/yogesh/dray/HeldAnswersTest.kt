package com.yogesh.dray

import com.yogesh.dray.model.HeldAnswers
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HeldAnswersTest {
    private fun held(server: String, vararg ids: String) =
        HeldAnswers.Held(server, "respond_permission", JsonObject(emptyMap()), ids.toList())

    @Test fun aHeldAnswerKeepsItsCardClosed() {
        val h = HeldAnswers()
        h.hold(held("box", "p1", "p2"))
        assertTrue(h.has("p2"))
        assertFalse(h.has("p3"))
        assertFalse(h.has(null))
    }

    @Test fun flushSendsOnlyThatServersAndDropsThem() = runBlocking {
        val h = HeldAnswers()
        h.hold(held("box", "p1"))
        h.hold(held("vps", "p2"))
        val sent = mutableListOf<String>()
        h.flush("box", up = { true }) { sent += it.requestIds }
        assertEquals(listOf("p1"), sent)
        assertFalse(h.has("p1"))
        assertTrue(h.has("p2"))
    }

    @Test fun aRefusalDropsButADropKeeps() = runBlocking {
        val h = HeldAnswers()
        h.hold(held("box", "gone"))
        h.flush("box", up = { true }) { throw IllegalStateException("no such request") }
        assertFalse("a task gone has nobody to tell", h.has("gone"))

        h.hold(held("box", "a"))
        h.hold(held("box", "b"))
        h.flush("box", up = { false }) { throw IllegalStateException("Not connected") }
        assertTrue(h.has("a"))
        assertTrue("the round stops at the first drop", h.has("b"))
    }
}
