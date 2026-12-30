package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.Stage
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.task
import com.yogesh.dray.wire.bool
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant

/** Tasks on a machine that stops: what the phone still draws of them (#2888). */
class DownMachineTest {
    private val box = ScriptedServer()
    private val bots = ScriptedServer()
    private var row = row()
    private val task = SessionKey("box", "t")
    private val phone by lazy {
        box.says["list_session_index_items"] = { a -> if (a["archived"].bool == true) emptyList<Any>() else listOf(row) }
        for (s in listOf(box, bots)) for (cmd in listOf("list_bots", "list_projects")) s.says[cmd] = { emptyList<Any>() }
        bots.says["list_session_index_items"] = { emptyList<Any>() }
        Phone(box, bots).also { it.connected() }
    }
    private val store get() = phone.store

    @After fun close() {
        phone.close()
        box.close()
        bots.close()
    }

    private fun row(status: String = "idle", modified: String = T0, vararg more: Pair<String, Any?>) = jsonOf(
        "sessionId" to "t", "harness" to "claude_code", "cwd" to "/p", "projectPath" to "/p", "title" to "Task", "status" to status,
        "modified" to modified, "created" to T0, "model" to "haiku", "permissionMode" to "auto", *more,
    )

    private fun known(vararg known: Any?) = bots.event("bot_stalls_changed", jsonOf(
        "botId" to "b", "chatId" to "c", "rows" to emptyList<Any>(), "tasks" to 0, "judged" to listOf("t"), "lastKnown" to known.toList(),
    ))

    private val aside = jsonOf("sessionId" to "t", "archived" to false, "aside" to true, "pinned" to false, "modified" to T0)

    private fun stage() = phone.onMain { store.runs(null).firstOrNull { r -> r.rows.any { it.key == task } }?.stage }
    private fun working() = phone.onMain { store.working(task) }

    /** Opens the app again on what it kept, `before` coming between. */
    private fun relaunch(before: () -> Unit) {
        phone.until("the cache") { phone.cached("box")?.items?.size == 1 }
        before()
        phone.relaunch()
        phone.until("the bots' server") { "bots" in store.vouched }
        assertTrue("the cache was not drawn", task in store.items)
    }

    @Test fun `a cached working task on a server that stays down is not working`() {
        row = row("in_progress")
        relaunch(box::close)
        assertTrue(store.items[task]!!.busy)
        assertFalse(working())
    }

    @Test fun `a cached working task works again once its server says so`() {
        row = row("in_progress")
        relaunch { box.held += "list_session_index_items" }
        val read = box.next("list_session_index_items")
        assertFalse("working on the cache's word alone", working())
        box.answer(read, listOf(row))
        phone.until("the task") { store.working(task) }
    }

    @Test fun `a working task stops once its server is lost, and coming back to the app leaves it so`() {
        row = row("in_progress")
        val shell = jsonOf("type" to "background_tasks_changed", "tasks" to listOf(jsonOf("taskId" to "b", "taskType" to "local_bash")))
        box.live = jsonOf("tasks" to listOf(jsonOf("id" to "e", "sessionId" to "u", "payload" to shell)))
        val background = SessionKey("box", "u")
        phone.until("the turn") { store.working(task) && store.inBackground(background) }
        box.close()
        phone.until("the drop") { store.serverState["box"] != ConnState.Connected }
        assertTrue("the orb blinks on every short drop", working())
        phone.until("lost", seconds = 20) { "box" in store.lost }
        assertFalse(working())
        assertFalse(phone.onMain { store.inBackground(background) })
        phone.onMain { store.resume() }
        assertFalse(working())
    }

    @Test fun `a task set aside before its machine stopped files as set aside`() {
        relaunch(box::close)
        assertNotEquals(Stage.Aside, stage())
        known(aside)
        phone.until("set aside") { store.task(task)?.aside == true }
        assertEquals(Stage.Aside, stage())
        known(jsonOf("sessionId" to "t", "archived" to true))
        phone.until("settled") { store.task(task)?.archived == true }
        assertEquals(null, stage())
    }

    @Test fun `a change waiting to be sent goes over what the machine last said`() {
        relaunch(box::close)
        known(aside)
        val back = jsonOf("machine" to "m", "sessionId" to "t", "aside" to false, "at" to LATER)
        bots.event("held_flags_changed", jsonOf("held" to listOf(back), "landed" to emptyList<Any>()))
        phone.until("brought back") { store.task(task)?.let { it.aside == false && it.modified == LATER } == true }
        assertNotEquals(Stage.Aside, stage())
    }

    @Test fun `a machine back up speaks for itself, though the bots' server has yet to hear it`() {
        relaunch { box.held += "list_session_index_items" }
        val read = box.next("list_session_index_items")
        known(aside)
        phone.until("set aside, its own list not in yet") { store.task(task)?.aside == true }
        // Brought back meanwhile.
        box.answer(read, listOf(row(modified = LATER, more = arrayOf("aside" to false))))
        phone.until("brought back") { store.task(task)?.aside == false }
        assertNotEquals(Stage.Aside, stage())
        assertTrue("the bots' server still says otherwise", store.botState.lastKnown["t"]?.aside == true)
    }

    private companion object {
        val T0: String = Instant.now().minusSeconds(3600).toString()
        val LATER: String = Instant.now().minusSeconds(60).toString()
    }
}
