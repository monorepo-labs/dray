package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.store.TaskState
import com.yogesh.dray.store.overlayHeld
import com.yogesh.dray.store.taskGroups
import com.yogesh.dray.wire.HeldFlag
import com.yogesh.dray.wire.SessionItem
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class HeldTasksTest {
    private fun item(id: String, aside: Boolean? = null, pinned: Boolean? = null) =
        SessionItem(sessionId = id, aside = aside, pinned = pinned, modified = "2026-12-01T10:00:00Z")

    @Test fun heldFlagsDecodeAsTheServerSendsThem() {
        // `held_flags_changed` as `held_flags::announce` writes it; a held settle carries `archived` alone.
        val frame = wireJson.parseToJsonElement(
            """{"held":[{"machine":"m","sessionId":"a","aside":true,"pinned":false,"at":"2026-12-01T10:00:00Z"},
               {"machine":"m","sessionId":"b","archived":true,"removeWorktree":true,"head":"feat","at":"2026-12-01T10:00:00Z"}],"landed":[]}""",
        )
        val held = decodeList<HeldFlag>(frame["held"])
        assertEquals(listOf("a", "b"), held.map { it.sessionId })
        assertEquals(true, held[1].archived)
        assertNull(held[1].aside)
    }

    @Test fun aHeldSettleArchivesAndAHeldAsideFades() {
        val settled = overlayHeld(item("b"), HeldFlag("b", archived = true))
        assertEquals(true, settled.archived)
        assertNull(settled.aside)
        val aside = overlayHeld(item("a", pinned = true), HeldFlag("a", aside = true, pinned = false))
        assertEquals(true, aside.aside)
        assertEquals(false, aside.pinned)
        val plain = item("c")
        assertSame(plain, overlayHeld(plain, null))
    }

    @Test fun bringingBackRestartsTheClockFromTheHeldTime() {
        val back = overlayHeld(item("a", aside = true), HeldFlag("a", aside = false, at = "2026-12-05T10:00:00Z"))
        assertEquals("2026-12-05T10:00:00Z", back.modified)
        assertEquals(false, back.aside)
        // Older than the row: the row's own time stands.
        assertEquals("2026-12-01T10:00:00Z", overlayHeld(item("a"), HeldFlag("a", aside = false, at = "2026-11-01T10:00:00Z")).modified)
    }

    @Test fun everyStateTakesItsOwnLabelledGroupEvenAlone() {
        val states = mapOf("w" to TaskState.Busy, "i" to TaskState.Idle, "r" to TaskState.Ready, "q" to TaskState.Asking)
        val rows = listOf("w", "i", "r", "q", "p", "x").map { id ->
            SessionKey("s", id) to item(id, aside = (id == "x").takeIf { it }, pinned = (id == "p").takeIf { it })
        }
        val groups = taskGroups(rows) { k, _ -> states[k.id] ?: TaskState.Idle }
        assertEquals(
            listOf(TaskState.Pinned, TaskState.Asking, TaskState.Ready, TaskState.Idle, TaskState.Busy, TaskState.Aside),
            groups.map { it.state },
        )
        assertEquals(listOf("Pinned", "Needs you", "Ready to merge", "Idle", "Working", null), groups.map { it.state.label })
        assertEquals(listOf("p"), groups[0].rows.map { it.id })
        assertTrue(groups.all { it.rows.size == 1 })
    }

    @Test fun rowsKeepTheirOrderInsideAGroup() {
        val rows = listOf("c", "a", "b").map { SessionKey("s", it) to item(it) }
        assertEquals(listOf("c", "a", "b"), taskGroups(rows) { _, _ -> TaskState.Idle }.single().rows.map { it.id })
        assertEquals(emptyList<Any>(), taskGroups(emptyList()) { _, _ -> TaskState.Idle })
    }
}
