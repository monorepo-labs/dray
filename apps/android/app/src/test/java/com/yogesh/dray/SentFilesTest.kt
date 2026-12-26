package com.yogesh.dray

import com.yogesh.dray.model.Outgoing
import com.yogesh.dray.model.queuedPictures
import com.yogesh.dray.model.queuedText
import com.yogesh.dray.model.SentRun
import com.yogesh.dray.model.sentRuns
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.videoLength
import com.yogesh.dray.store.cancelQueued
import com.yogesh.dray.store.fileName
import com.yogesh.dray.store.NEW_SESSION
import com.yogesh.dray.store.Picked
import com.yogesh.dray.store.TileState
import com.yogesh.dray.ui.megabytes
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.Queued
import com.yogesh.dray.wire.str
import java.nio.file.Files
import kotlinx.serialization.json.JsonArray
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Attachments (#2773): how a sent file reads, and the way from a tray to the server and back. */
class SentFilesTest {
    private val up = "/home/u/.dray/attachments/uploads/7f"

    @Test fun `each way the server names a file is cut to its name`() {
        assertEquals(
            listOf(SentRun("read this\n", false), SentRun("@a.pdf", true), SentRun(" ", false), SentRun("@my notes.txt", true)),
            sentRuns("read this\n@$up/a.pdf @\"$up/my notes.txt\""),
        )
        assertEquals(listOf(SentRun("@say \"hi\".txt", true)), sentRuns("Attached file: $up/say \"hi\".txt"))
        // Typed by hand, so left as written.
        assertEquals(listOf(SentRun("see @/etc/hosts and me@x.com", false)), sentRuns("see @/etc/hosts and me@x.com"))
    }

    @Test fun `a queued message reads as it will once sent`() {
        val q = Queued("q1", "look", attachmentPaths = listOf("$up/p.jpg", "$up/my notes.txt"))
        assertEquals("look\n@\"$up/my notes.txt\"", queuedText(q))
        assertEquals(listOf(ImageRef(path = "$up/p.jpg")), queuedPictures(q))
        assertEquals("look", queuedText(Queued("q2", "look")))
    }

    @Test fun `a send is known in the log by its files, and its pictures counted`() {
        fun said(text: String, pictures: Int = 0) = Payload.UserMessage(text, null, null, false, List(pictures) { ImageRef(path = "/x/$it.png") }, false, null)
        val file = Outgoing("look", listOf("$up/p.jpg", "$up/a.pdf"), listOf("$up/a.pdf"))
        assertTrue(file.isLogged(said("look\n@$up/a.pdf", 1)))
        assertFalse(file.isLogged(said("look", 1)))
        assertFalse(file.isLogged(said("look\n@$up/a.pdf")))
        val picture = Outgoing("", listOf("$up/p.jpg"))
        assertTrue(picture.isLogged(said("", 1)))
        assertFalse(picture.isLogged(said("")))
    }

    @Test fun `names and sizes`() {
        assertEquals("Pasted image.png", fileName(null, "png", true))
        assertEquals("a.pdf", fileName("../b/a.pdf", "pdf", false))
        assertEquals("photo.jpg", fileName("photo", "jpg", true))
        assertEquals(101L, megabytes(100L * 1024 * 1024 + 1))
        assertEquals("0:14", videoLength(14_900))
        assertEquals("1:02:03", videoLength(3_723_000))
    }

    private val server = ScriptedServer()
    private val phone = Phone(server).also { it.connected() }
    private val store = phone.store
    private val chat = SessionKey("box", "s1")

    @After fun close() {
        phone.close()
        server.close()
    }

    private fun picked(name: String, bytes: Int = 200_000): Picked = phone.onMain {
        val f = Files.createTempFile(phone.context.filesDir.toPath(), "x", name).toFile().apply { writeBytes(ByteArray(bytes)) }
        Picked(null, name, f.length()).also { it.file = f }
    }

    private fun paths(a: kotlinx.serialization.json.JsonElement?) = (a["attachmentPaths"] as JsonArray).map { it.str }

    @Test fun `a message names what was uploaded, in order, and empties the tray`() {
        val files = listOf(picked("a b.jpg"), picked("c.pdf"))
        phone.onMain { store.trays.set(chat, files); store.trays.start("box", files) }
        phone.until("both up") { store.trays.ready(chat, "box") }
        assertEquals(setOf("a b.jpg 200000", "c.pdf 200000"), server.uploaded.toSet())
        server.says["get_session_by_id"] = { jsonOf("sessionId" to "s1", "harness" to "claude_code", "model" to "haiku", "cwd" to "/x", "projectPath" to "/x", "events" to emptyList<Any>()) }
        server.held += "send_msg"
        phone.screen { store.send(chat, "", files = files) }
        val sent = server.next("send_msg")
        assertEquals(listOf("/home/u/.dray/attachments/uploads/0/a b.jpg", "/home/u/.dray/attachments/uploads/0/c.pdf"), paths(sent.args))
        server.answer(sent, jsonOf("queued" to null))
        phone.until("an empty tray") { store.trays[chat].isEmpty() }
    }

    @Test fun `a refused upload holds Send until it is tried again`() {
        val p = picked("a.jpg")
        server.lands = { "" }
        phone.onMain { store.trays.set(chat, listOf(p)); store.trays.start("box", listOf(p)) }
        phone.until("the failed tile") { p.state("box") == TileState.Failed }
        assertFalse(phone.onMain { store.trays.ready(chat, "box") })
        server.lands = { "/up/$it" }
        phone.onMain { store.trays.retry("box", p) }
        phone.until("up") { store.trays.ready(chat, "box") }
    }

    @Test fun `one over the limit is never sent, and none is ready with it`() {
        val p = phone.onMain { Picked(null, "big.mov", 248L shl 20) }
        phone.onMain { store.trays.set(NEW_SESSION, listOf(p)); store.trays.start("box", listOf(p)) }
        assertEquals(TileState.Large, phone.onMain { p.state("box") })
        assertFalse(phone.onMain { store.trays.ready(NEW_SESSION, null) })
        assertTrue(server.uploaded.isEmpty())
    }

    @Test fun `one its own app is still describing holds Send`() {
        phone.onMain { store.trays.set(chat, listOf(Picked(null))) }
        assertFalse(phone.onMain { store.trays.ready(chat, "box") })
    }

    @Test fun `a queued message taken back brings its files with it`() {
        val p = picked("a.jpg")
        phone.onMain { store.trays.set(chat, listOf(p)); store.trays.start("box", listOf(p)) }
        phone.until("up") { store.trays.ready(chat, "box") }
        val path = phone.onMain { p.landedOn("box")!! }
        phone.onMain {
            store.queued[chat] = listOf(Queued("q1", "look", attachmentPaths = listOf(path, "/up/other.pdf")))
            store.trays.wentOut(chat, listOf(p))
        }
        server.says["cancel_queued"] = { jsonOf("id" to "q1", "text" to "look", "attachmentPaths" to listOf(path, "/up/other.pdf")) }
        phone.onMain { store.cancelQueued(chat) }
        val back = phone.onMain { store.trays[chat] }
        assertEquals(listOf("a.jpg", "other.pdf"), back.map { it.name })
        assertEquals(path, phone.onMain { back[0].landedOn("box") })
        assertTrue(phone.onMain { store.trays.ready(chat, "box") })
        assertEquals("look", phone.onMain { store.drafts[chat] })
    }
}
