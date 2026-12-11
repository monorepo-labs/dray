package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.switcherOrder
import org.junit.Assert.assertEquals
import org.junit.Test

class SwitcherTest {
    private fun k(id: String) = SessionKey("srv", id)

    @Test fun botsLeadThenTheListsRows() {
        assertEquals(listOf(k("bot"), k("a"), k("b")), switcherOrder(listOf(k("bot")), listOf(k("a"), k("b")), k("a")))
    }

    @Test fun aChatTheListDoesntShowLeads() {
        assertEquals(listOf(k("settled"), k("bot"), k("a")), switcherOrder(listOf(k("bot")), listOf(k("a")), k("settled")))
    }

    @Test fun noCardTwice() {
        assertEquals(listOf(k("a"), k("b")), switcherOrder(listOf(k("a")), listOf(k("a"), k("b")), k("b")))
    }
}
