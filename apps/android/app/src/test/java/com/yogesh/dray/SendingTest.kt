package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.store.botStartDraft
import com.yogesh.dray.store.startBotChat
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A send still out when its screen closes (#2455). */
class SendingTest {
    private val server = ScriptedServer()
    private val phone = Phone(server).also { it.connected() }
    private val store = phone.store

    @After fun close() {
        phone.close()
        server.close()
    }

    @Test fun `a chat opened again holds Send until the send that is out ends`() {
        val chat = SessionKey("box", "s1")
        server.held += "get_session_by_id"
        val dock = phone.screen { store.send(chat, "hello") }
        val read = server.next("get_session_by_id")
        dock.cancel()
        assertTrue(phone.onMain { chat in store.sending })
        server.answer(read, null)
        phone.until("Send back") { chat !in store.sending }
    }

    @Test fun `a bot's first message goes out though its page was closed`() {
        val bot = Bot("b1", "Bot", "/bot")
        phone.onMain { store.drafts[botStartDraft("box", bot)] = "hello" }
        server.held += listOf("list_models", "send_msg")
        val page = phone.screen { store.startBotChat("box", bot, "hello") }
        val models = server.next("list_models")
        page.cancel()
        server.answer(models, emptyList<Any>())
        val sent = server.next("send_msg")
        assertTrue(sent.args["prompt"].str == "hello" && sent.args["cwd"].str == "/bot")
        server.answer(sent, jsonOf("queued" to null))
        phone.until("an empty box") { botStartDraft("box", bot) !in store.drafts }
    }

    @Test fun `what is typed while a bot's first message goes out is in its chat's box`() {
        val bot = Bot("b1", "Bot", "/bot")
        val page = botStartDraft("box", bot)
        phone.onMain { store.drafts[page] = "hello" }
        server.held += "send_msg"
        var chat: SessionKey? = null
        phone.screen { chat = store.startBotChat("box", bot, "hello") }
        val sent = server.next("send_msg")
        phone.onMain { store.drafts[page] = "and tidy up" }
        server.answer(sent, jsonOf("queued" to null))
        phone.until("the chat") { chat != null }
        assertEquals("and tidy up", phone.onMain { store.drafts[chat!!] })
        assertTrue(phone.onMain { page !in store.drafts })
    }
}
