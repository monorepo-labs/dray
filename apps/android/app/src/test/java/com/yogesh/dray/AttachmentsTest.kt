package com.yogesh.dray

import com.yogesh.dray.model.attachments
import com.yogesh.dray.model.matching
import com.yogesh.dray.model.mixed
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

// The desktop's `sessionMedia` and iOS's `attachments`, against the shapes `list_attachments` sends.
class AttachmentsTest {
    private fun event(id: String, payload: String, subagent: String? = null): AgentEvent =
        AgentEvent.decode(wireJson.parseToJsonElement(
            """{"id":"$id","sessionId":"s","ts":"2026-11-21T06:00:0${id.last()}Z","payload":$payload${subagent?.let { ",\"subagent\":$it" } ?: ""}}""",
        ))!!

    private val rec = "/home/u/.dray/browser/recordings/s1/2026-11-21T06-00-00.mp4"

    private val events = listOf(
        event("1", """{"type":"user_message","text":"look","images":[{"path":"/home/u/.dray/attachments/s/0b9c2a4e-1f2d-4c3b-9a8e-7d6c5b4a3f21.png"}]}"""),
        event("2", """{"type":"tool_call_started","callId":"c1","name":"Read","toolType":"read","input":{"file_path":"/tmp/shots/hero.png"}}"""),
        event("3", """{"type":"tool_call_completed","callId":"c1","result":{"text":"","isError":false,"images":[{"path":"/tmp/x/1.png"}]}}"""),
        event("4", """{"type":"tool_call_started","callId":"c2","name":"Bash","toolType":"bash","input":{"command":"cd /tmp && dray browser record stop"}}"""),
        event("5", """{"type":"tool_call_completed","callId":"c2","result":{"text":"Saved $rec","isError":false,"images":[]}}"""),
        // Another session's send arrives as a user message too: the agent's, not the reader's.
        event("6", """{"type":"user_message","text":"report","images":[{"path":"/tmp/task.png"}],"from":{"title":"Task","sessionId":"t"}}"""),
        // Named again in the reply: listed once, where it was named last, as iOS lists it.
        event("7", """{"type":"assistant_text","text":"Here it is: $rec"}"""),
        event("8", """{"type":"tool_call_completed","callId":"c9","result":{"text":"","isError":false,"images":[{"path":"/tmp/sub.png"}]}}""", subagent = """{"id":"a"}"""),
    )

    @Test fun newestFirstEachOnceWithWhoSentIt() {
        val list = attachments(events)
        assertEquals(listOf(rec, "/tmp/task.png", "/tmp/x/1.png", "/home/u/.dray/attachments/s/0b9c2a4e-1f2d-4c3b-9a8e-7d6c5b4a3f21.png"), list.map { it.id })
        assertEquals(listOf(false, false, false, true), list.map { it.byYou })
        assertEquals("2026-11-21T06:00:07Z", list[0].at)
    }

    @Test fun namesComeFromTheCallAndDropTheExtension() {
        val list = attachments(events)
        // The result's own file is a temp copy; the call names what was read.
        assertEquals("hero", list.first { it.id == "/tmp/x/1.png" }.name)
        // A kept copy's id says nothing.
        assertEquals("Image", list.last().name)
        assertEquals("2026-11-21T06-00-00", list.first { it.video != null }.name)
    }

    @Test fun aCallElsewhereStillNamesThePicture() {
        val calls = events.filter { it.id == "2" }
        val list = attachments(events.filter { it.id != "2" }, named = calls)
        assertEquals("hero", list.first { it.id == "/tmp/x/1.png" }.name)
    }

    @Test fun aPathInAnyOtherResultIsNoRecording() {
        val read = listOf(
            event("1", """{"type":"tool_call_started","callId":"c1","name":"Read","toolType":"read","input":{"file_path":"/tmp/fixture.txt"}}"""),
            event("2", """{"type":"tool_call_completed","callId":"c1","result":{"text":"$rec","isError":false,"images":[]}}"""),
        )
        assertTrue(attachments(read).isEmpty())
    }

    @Test fun filtersApplyOnlyWhereBothSidesAre() {
        val list = attachments(events)
        assertTrue(mixed(list))
        assertEquals(1, matching(list, true).size)
        assertEquals(3, matching(list, false).size)
        val agentOnly = list.filter { !it.byYou }
        assertFalse(mixed(agentOnly))
        assertEquals(3, matching(agentOnly, true).size)
    }
}
