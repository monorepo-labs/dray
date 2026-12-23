package com.yogesh.dray

import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.ProjectKey
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.NewTask
import com.yogesh.dray.store.botSend
import com.yogesh.dray.store.cancelQueued
import com.yogesh.dray.store.mergeTask
import com.yogesh.dray.wire.bool
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The store against a server whose replies and events land in the unlucky order (#2455). */
class SyncTest {
    private val server = ScriptedServer()
    private val chat = SessionKey("box", "s1")
    private var rows = listOf(row("s1"))
    private val phone by lazy {
        server.says["list_session_index_items"] = { a -> if (a["archived"].bool == true) emptyList<Any>() else rows }
        server.says["get_session_by_id"] = { a -> row(a["sessionId"].str!!) }
        Phone(server).also { it.connected() }
    }
    private val store get() = phone.store

    @After fun close() {
        phone.close()
        server.close()
    }

    private fun row(id: String, title: String = "Old title", status: String = "idle", cwd: String = "/p", harness: String = "claude_code", vararg more: Pair<String, Any?>) = jsonOf(
        "sessionId" to id, "harness" to harness, "cwd" to cwd, "projectPath" to cwd, "title" to title, "status" to status,
        "modified" to "2026-01-01T00:00:00Z", "created" to "2026-01-01T00:00:00Z", "model" to "opus", "permissionMode" to "auto", *more,
    )

    private fun event(id: String, type: String = "user_message", vararg more: Pair<String, Any?>) =
        jsonOf("id" to id, "sessionId" to "s1", "payload" to jsonOf("type" to type, *more, "text" to id))

    private fun ask(id: String) = event(id, "permission_requested", "requestId" to id, "toolName" to "Bash", "options" to listOf(jsonOf("id" to "ok", "label" to "Allow")))
    private fun queue(vararg ids: String) = jsonOf("sessionId" to "s1", "queued" to ids.map { jsonOf("id" to it, "text" to it) })
    private fun drawn() = store.transcripts[chat]?.events?.map { it.id }

    /** Opens s1 on `events`. */
    private fun opened(vararg events: String, olderBefore: Int? = null) {
        store
        server.says["get_session_by_id"] = { row("s1", more = arrayOf("events" to events.map { event(it) }, "olderBefore" to olderBefore)) }
        phone.onMain { store.load(chat) }
        assertEquals(events.toList(), drawn())
    }

    private fun answerRead(call: ScriptedServer.Call, vararg events: String, olderBefore: Int? = null) =
        server.answer(call, row("s1", more = arrayOf("events" to events.map { event(it) }, "olderBefore" to olderBefore)))

    @Test fun `an answer held while the link was down outlives a second drop`() {
        store
        server.live = jsonOf("asks" to listOf(ask("a1")))
        server.held += "respond_permission"
        // Down: the card closes and its answer waits.
        phone.onMain { store.connection("box")!!.stop() }
        phone.onMain { store.serverState["box"] = ConnState.Connecting(1) }
        assertTrue(phone.onMain { store.respond(chat, "a1", "ok") })
        phone.onMain { store.connection("box")!!.retryNow() }
        server.next("respond_permission")
        server.drop()
        server.answer(server.next("respond_permission"), null)
        phone.until("the card stays closed") { store.asks[chat].isNullOrEmpty() }
    }

    @Test fun `a message goes out and leaves the box though its chat was closed`() {
        store
        server.held += listOf("get_session_by_id", "send_msg")
        phone.onMain { store.drafts[chat] = "hello" }
        val dock = phone.screen { store.send(chat, "hello") }
        val read = server.next("get_session_by_id")
        dock.cancel()
        server.answer(read, row("s1"))
        val sent = server.next("send_msg")
        assertEquals("hello", sent.args["prompt"].str)
        server.answer(sent, jsonOf("queued" to null))
        phone.until("an empty box") { chat !in store.drafts }
        assertNull(store.lastError)
    }

    @Test fun `closing a chat on an answer says no error`() {
        store
        server.held += "respond_permission"
        server.event("agent_event", ask("a1"))
        phone.until("the card") { store.isAsking(chat) }
        val card = phone.screen { store.respond(chat, "a1", "ok") }
        val sent = server.next("respond_permission")
        card.cancel()
        server.answer(sent, null)
        phone.until("the card closes") { !store.isAsking(chat) }
        assertNull(store.lastError)
    }

    @Test fun `words taken back land in the box though the chat was closed`() {
        store
        server.held += "cancel_queued"
        server.event("queue_changed", queue("later"))
        phone.until("the bubble") { store.queued[chat] != null }
        val page = phone.screen { store.cancelQueued(chat) }
        val asked = server.next("cancel_queued")
        page.cancel()
        server.answer(asked, jsonOf("id" to "later", "text" to "later"))
        phone.until("the words") { store.drafts[chat] == "later" }
    }

    @Test fun `a pull cut off by opening a chat is no failure to read the list`() {
        store
        server.held += "list_session_index_items"
        val list = phone.screen { store.refresh() }
        val read = server.next("list_session_index_items")
        list.cancel()
        server.answer(read, listOf(row("s1", title = "New title")))
        phone.until("the list") { store.items[chat]?.title == "New title" }
        assertNull(store.loadErrors["box"])
    }

    @Test fun `what lands while a chat is first read is kept`() {
        store
        server.held += "get_session_by_id"
        val page = phone.screen { store.load(chat) }
        val read = server.next("get_session_by_id")
        server.event("agent_event", event("e2"))
        answerRead(read, "e1")
        phone.until("the read") { drawn() != null }
        assertEquals(listOf("e1", "e2"), drawn())
    }

    @Test fun `a list read keeps what events said while it was out`() {
        rows = listOf(row("s1"), row("s2"), row("s3"), row("s4", status = "completed"))
        store
        server.held += "list_session_index_items"
        val list = phone.screen { store.refresh() }
        val read = server.next("list_session_index_items")
        server.event("session_title", jsonOf("sessionId" to "s1", "title" to "New title"))
        server.event("session_deleted", jsonOf("sessionId" to "s2"))
        server.event("session_changed", row("s3", more = arrayOf("archived" to true)))
        server.event("session_status", jsonOf("sessionId" to "s4", "status" to "idle", "modified" to null))
        server.event("session_created", row("s5"))
        server.answer(read, rows)
        server.held.clear()
        phone.until("the pull ends") { list.isCompleted }
        val now = store.items.mapKeys { it.key.id }
        assertEquals("New title", now["s1"]?.title)
        assertFalse("s2 was deleted", "s2" in now)
        assertEquals("s3 was settled", true, now["s3"]?.archived)
        assertEquals("s4 was read", "idle", now["s4"]?.status)
        assertTrue("s5 was started", "s5" in now)
    }

    @Test fun `a send's own read keeps a rename that overtook it`() {
        store
        server.held += "get_session_by_id"
        val dock = phone.screen { store.send(chat, "hello") }
        val read = server.next("get_session_by_id")
        server.event("session_title", jsonOf("sessionId" to "s1", "title" to "New title"))
        server.answer(read, row("s1"))
        phone.until("the send ends") { dock.isCompleted }
        assertEquals("New title", store.items[chat]?.title)
    }

    @Test fun `an older page from before a catch-up is dropped, not laid over a gap`() {
        opened("e10", "e11", olderBefore = 10)
        server.held += listOf("get_session_by_id", "get_session_page")
        phone.onMain { store.loadOlder(chat) }
        val page = server.next("get_session_page")
        phone.onMain { store.retryLoad(chat) }
        answerRead(server.next("get_session_by_id"), "e20", "e21", olderBefore = 20)
        phone.until("the catch-up") { drawn() == listOf("e20", "e21") }
        answerRead(page, "e8", "e9", olderBefore = 8)
        phone.until("the page answers") { chat !in store.olderLoading }
        assertEquals(listOf("e20", "e21"), drawn())
        assertEquals(20, store.transcripts[chat]?.olderBefore)
    }

    @Test fun `a queued message that went out before its reply leaves no bubble`() {
        store
        server.held += "send_msg"
        val dock = phone.screen { store.send(chat, "hello") }
        val sent = server.next("send_msg")
        server.event("queue_changed", queue("q1"))
        server.event("queue_changed", queue())
        server.answer(sent, jsonOf("queued" to jsonOf("id" to "q1", "text" to "hello")))
        phone.until("the send ends") { dock.isCompleted }
        assertTrue(store.queued[chat].isNullOrEmpty())
    }

    @Test fun `a Cancel that came too late leaves the next queued message drawn`() {
        store
        server.held += "cancel_queued"
        server.event("queue_changed", queue("q1"))
        phone.until("the bubble") { store.queued[chat] != null }
        val page = phone.screen { store.cancelQueued(chat) }
        val asked = server.next("cancel_queued")
        server.event("queue_changed", queue("q2"))
        server.answer(asked, null)
        phone.until("the cancel ends") { page.isCompleted }
        assertEquals(listOf("q2"), store.queued[chat]?.map { it.id })
    }

    @Test fun `words taken back beside a send stay without the words that went`() {
        store
        server.held += "send_msg"
        phone.onMain { store.drafts[chat] = "second" }
        val dock = phone.screen {
            // The dock's own rule on main, where the store leaves the box to it.
            if (store.send(chat, "second") && store.drafts[chat] == "second") store.drafts.remove(chat)
        }
        val sent = server.next("send_msg")
        server.says["cancel_queued"] = { jsonOf("id" to "q1", "text" to "first") }
        phone.onMain { store.cancelQueued(chat) }
        server.answer(sent, jsonOf("queued" to null))
        phone.until("the send ends") { dock.isCompleted }
        assertEquals("first", store.drafts[chat])
    }

    private val models = mapOf("claude_code" to "opus", "codex" to "gpt")
    private fun newTask(): NewTask {
        server.says["agent_availability"] = { models.keys.map { jsonOf("harness" to it, "available" to true) } }
        server.says["list_models"] = { a -> listOf(jsonOf("id" to models[a["harness"].str])) }
        server.says["list_projects"] = { listOf(jsonOf("path" to "/p", "name" to "p")) }
        store
        phone.until("the project") { store.projects["box"] != null }
        return phone.onMain { NewTask(store, phone.context).also { it.load(); it.text = "fix it" } }
    }

    @Test fun `a task starts and leaves the box though the list was left`() {
        val task = newTask()
        assertTrue(phone.onMain { task.ready })
        server.held += "send_msg"
        val dock = phone.screen { task.start() }
        val sent = server.next("send_msg")
        dock.cancel()
        server.answer(sent, jsonOf("snapshot" to row(sent.args["sessionId"].str!!)))
        phone.until("an empty box") { !task.hasText && !task.sending }
        assertNull(task.failure)
    }

    @Test fun `a new task keeps the title that landed before its reply`() {
        val task = newTask()
        server.held += "send_msg"
        val dock = phone.screen { task.start() }
        val sent = server.next("send_msg")
        val id = sent.args["sessionId"].str!!
        server.event("session_created", row(id))
        server.event("session_title", jsonOf("sessionId" to id, "title" to "New title"))
        server.answer(sent, jsonOf("snapshot" to row(id)))
        phone.until("the start ends") { dock.isCompleted }
        assertEquals("New title", store.items[SessionKey("box", id)]?.title)
    }

    @Test fun `a switch of agent never sends the last one's model`() {
        val task = newTask()
        server.held += listOf("list_models", "send_msg")
        // To the other agent and back before its models answer, then to it again and Start.
        val first = phone.screen { task.pickHarness("codex"); task.load() }
        server.next("list_models")
        phone.onMain { task.pickHarness("claude_code") }
        first.cancel()
        phone.until("the load stops") { first.isCompleted }
        phone.screen { task.pickHarness("codex"); task.start() }
        val sent = server.next("send_msg")
        assertEquals("codex", sent.args["harness"].str)
        assertEquals(Picks.defaultModel["codex"], sent.args["model"].str)
    }

    @Test fun `picks read as the link drops still start on the model last picked`() {
        store
        server.held += "agent_availability"
        val task = phone.onMain { NewTask(store, phone.context) }
        val load = phone.screen { task.load() }
        server.next("agent_availability")
        server.drop()
        phone.until("the load ends") { load.isCompleted }
        assertEquals(Picks.defaultModel["claude_code"], phone.onMain { task.modelId })
    }

    @Test fun `leaving on a merge says no error, and its PR is read again`() {
        store
        server.held += "merge_pr"
        val page = phone.screen { store.mergeTask("box", "s1", "/p", 7, "fix", "squash") }
        val merge = server.next("merge_pr")
        page.cancel()
        server.says["pr_marks"] = { listOf(jsonOf("number" to 7, "headRefName" to "fix", "state" to "MERGED")) }
        server.answer(merge, true)
        phone.until("the merged PR") { store.marks[ProjectKey("box", "/p")]?.get("fix")?.state == "MERGED" }
        assertNull(store.lastError)
    }

    @Test fun `other words after a lost agent switch are sent, not taken for the first`() {
        rows = listOf(row("s1", cwd = "/bot"))
        server.says["get_session_by_id"] = { a -> if (a["sessionId"].str == "s1") row("s1", cwd = "/bot") else null }
        store
        server.held += "send_msg"
        val first = phone.screen { store.botSend(chat, "first", "codex", "gpt", null, null, null) }
        val made = server.next("send_msg").args["sessionId"].str!!
        server.drop()
        phone.until("the drop fails it") { first.isCompleted && store.serverState["box"] == ConnState.Connected }
        // It landed all the same.
        server.says["get_session_by_id"] = { a ->
            if (a["sessionId"].str == "s1") row("s1", cwd = "/bot")
            else row(made, cwd = "/bot", harness = "codex", more = arrayOf("events" to listOf(event("first"))))
        }
        val second = phone.screen { store.botSend(chat, "second", "codex", "gpt", null, null, null) }
        val sent = server.next("send_msg")
        assertEquals("second", sent.args["prompt"].str)
        assertEquals(made, sent.args["sessionId"].str)
        assertFalse(sent.args["isNewSession"].bool!!)
        server.answer(sent, jsonOf("queued" to null))
        phone.until("the send ends") { second.isCompleted }
    }

    @Test fun `words typed under a bot's reply while it goes out stay, the same ones too`() {
        store
        server.held += "send_msg"
        phone.onMain { store.drafts[chat] = "hello" }
        val dock = phone.screen { store.botSend(chat, "hello", null, null, null, null, null) }
        val sent = server.next("send_msg")
        phone.onMain { store.drafts[chat] = "hello\nhello" }
        server.answer(sent, jsonOf("queued" to null))
        phone.until("the send ends") { dock.isCompleted }
        assertEquals("hello", store.drafts[chat])
    }

    @Test fun `other words after a lost agent switch are sent though a try at them failed`() {
        rows = listOf(row("s1", cwd = "/bot"))
        server.says["get_session_by_id"] = { a -> if (a["sessionId"].str == "s1") row("s1", cwd = "/bot") else null }
        store
        server.held += "send_msg"
        val first = phone.screen { store.botSend(chat, "first", "codex", "gpt", null, null, null) }
        val made = server.next("send_msg").args["sessionId"].str!!
        server.drop()
        phone.until("the drop fails it") { first.isCompleted && store.serverState["box"] == ConnState.Connected }
        val landed = row(made, cwd = "/bot", harness = "codex", more = arrayOf("events" to listOf(event("first"))))
        // The link goes again as the retry reads what the first one did.
        server.held += "get_session_by_id"
        val retry = phone.screen { store.botSend(chat, "second", "codex", "gpt", null, null, null) }
        server.answer(server.next("get_session_by_id"), row("s1", cwd = "/bot"))
        server.answer(server.next("get_session_by_id"), landed)
        server.next("get_session_by_id")
        server.held -= "get_session_by_id"
        server.says["get_session_by_id"] = { a -> if (a["sessionId"].str == "s1") row("s1", cwd = "/bot") else landed }
        server.drop()
        phone.until("the drop fails the retry") { retry.isCompleted && store.serverState["box"] == ConnState.Connected }
        val again = phone.screen { store.botSend(chat, "second", "codex", "gpt", null, null, null) }
        val sent = server.next("send_msg")
        assertEquals("second", sent.args["prompt"].str)
        assertEquals(made, sent.args["sessionId"].str)
        server.answer(sent, jsonOf("queued" to null))
        phone.until("the send ends") { again.isCompleted }
    }
}
