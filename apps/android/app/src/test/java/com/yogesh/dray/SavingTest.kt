package com.yogesh.dray

import com.yogesh.dray.model.draftAfterSave
import com.yogesh.dray.ui.BotRoutinesModel
import com.yogesh.dray.ui.DocDraft
import com.yogesh.dray.wire.Routine
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What is typed on a bot's pages while a save is out (#2840). */
class SavingTest {
    private val server = ScriptedServer()
    private val phone = Phone(server).also { it.connected() }
    private val doc = DocDraft(phone.store, "box", "/bot/docs/a.md")

    @After fun close() {
        phone.close()
        server.close()
    }

    private fun opened(text: String) {
        server.says["read_doc"] = { text }
        phone.onMain { doc.read() }
    }

    @Test fun `a routine's save keeps what was typed since, and drops what it sent`() {
        val routine = Routine(id = "r", name = "Check", prompt = "Read mail")
        val model = BotRoutinesModel(phone.store, "box", "b1")
        var name: String? = "Check mail"
        var prompt: String? = "Read mail twice"
        server.held += "update_routine"
        val save = phone.screen {
            val (sentName, sentPrompt) = name!! to prompt!!
            if (model.save(routine, sentName, sentPrompt)) { name = draftAfterSave(name, sentName); prompt = draftAfterSave(prompt, sentPrompt) }
        }
        val out = server.next("update_routine")
        phone.onMain { prompt = "Read mail twice, then rest" }
        server.answer(out, jsonOf("id" to "r", "name" to out.args["name"].str, "prompt" to out.args["prompt"].str))
        phone.until("the save's end") { save.isCompleted }
        assertNull(name)
        assertEquals("Read mail twice, then rest", prompt)
    }

    @Test fun `a doc's save keeps what was typed since as an edit of what was saved`() {
        opened("one")
        server.held += "save_doc"
        phone.onMain { doc.draft = "one two" }
        val save = phone.screen { doc.save(force = false) }
        val out = server.next("save_doc")
        phone.onMain { doc.draft = "one two three" }
        server.answer(out, "saved")
        phone.until("the save's end") { save.isCompleted }
        assertEquals("one two three", doc.draft)
        assertTrue(doc.changed)

        // The next save goes out against what this one wrote.
        phone.screen { doc.save(force = false) }
        val next = server.next("save_doc")
        assertEquals("one two", next.args["expect"].str)
        server.answer(next, "saved")
        phone.until("nothing left to save") { doc.draft == null && !doc.saving }
        assertEquals("one two three", doc.base)
    }

    @Test fun `a doc read again keeps what was typed while the read was out`() {
        opened("one")
        server.held += "read_doc"
        val read = phone.screen { doc.read() }
        val out = server.next("read_doc")
        phone.onMain { doc.draft = "one two" }
        server.answer(out, "one")
        phone.until("the read's end") { read.isCompleted }
        assertEquals("one two", doc.draft)
        assertFalse(doc.stale)
    }

    @Test fun `a doc that moved under an edit says so, until the file is put back`() {
        opened("one")
        phone.onMain { doc.draft = "one two" }
        opened("other")
        assertTrue(doc.stale)
        assertEquals("one two", doc.draft)
        opened("one")
        assertFalse(doc.stale)
    }
}
