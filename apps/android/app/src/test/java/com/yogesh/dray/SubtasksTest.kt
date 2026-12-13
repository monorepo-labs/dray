package com.yogesh.dray

import com.yogesh.dray.model.Entry
import com.yogesh.dray.model.Kids
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.kidsByParent
import com.yogesh.dray.model.nestTasks
import com.yogesh.dray.model.ownPr
import com.yogesh.dray.model.ownPrUnder
import com.yogesh.dray.model.subtasksOf
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.SessionItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** crew.test.ts's `kidsByParent` cases, restated. */
class SubtasksTest {
    private fun e(
        id: String, parent: String?, status: String = "idle", hidden: Boolean? = null, archived: Boolean? = null,
        adoptedBy: String? = null, routineRun: String? = null, created: String = "2026-12-01T10:00:00Z",
    ) = Entry(
        SessionKey("srv", id),
        SessionItem(id, status = status, parentSessionId = parent, hidden = hidden, archived = archived, adoptedBy = adoptedBy, routineRun = routineRun, created = created),
    )

    private val nobody: (SessionKey) -> Boolean = { false }

    @Test
    fun countsUnsettledChildrenAndSaysWhetherOneIsMidTurn() {
        val list = listOf(
            e("bot", null), e("t1", "bot"), e("t2", "bot"),
            e("c1", "t1", hidden = true), e("c2", "t1", hidden = true, status = "in_progress"),
            e("c3", "t2", hidden = true, archived = true), e("r", "t2", routineRun = "routine"),
        )
        val kids = kidsByParent(list, nobody)
        assertEquals(Kids(2, false), kids["bot"])
        assertEquals(Kids(2, true), kids["t1"])
        // Settled children and routine runs count for nothing.
        assertNull(kids["t2"])
    }

    @Test
    fun aChildStandingOnACardIsNotWorking() {
        val list = listOf(e("t", null), e("c", "t", status = "in_progress"))
        assertEquals(Kids(1, false), kidsByParent(list, { it.id == "c" })["t"])
    }

    @Test
    fun narrowsToTheChildrenOnlyLetsThrough() {
        val list = listOf(e("t", null), e("shown", "t"), e("hid", "t", hidden = true))
        assertEquals(Kids(1, false), kidsByParent(list, nobody) { it.hidden == true }["t"])
    }

    @Test
    fun aChildOfASettledParentCountsUnderTheSessionThatAdoptedIt() {
        val list = listOf(e("bot", null), e("t", "bot", archived = true), e("c", "t", adoptedBy = "bot"))
        assertEquals(Kids(1, false), kidsByParent(list, nobody)["bot"])
    }

    @Test
    fun aMachineListedTwiceCountsItsChildOnce() {
        val c = e("c", "t")
        val list = listOf(e("t", null), c, c.copy(key = SessionKey("shared", "c")))
        assertEquals(Kids(1, false), kidsByParent(list, nobody)["t"])
    }

    @Test
    fun subtasksAreDirectChildrenNewestStartedFirst() {
        val list = listOf(
            e("t", null),
            e("old", "t", created = "2026-12-01T09:00:00Z"),
            e("new", "t", created = "2026-12-01T11:00:00Z"),
            e("grandchild", "new"),
            e("gone", "t", archived = true),
        )
        assertEquals(listOf("new", "old"), subtasksOf(list, "t").map { it.key.id })
    }

    private fun pr(n: Int) = PrMark(n, "b$n", state = "OPEN", url = "https://github.com/o/r/pull/$n")

    @Test
    fun aSubtaskOnItsParentsBranchHasNoPrOfItsOwn() {
        assertNull(ownPr(pr(1), pr(1)))
        assertEquals(2, ownPr(pr(2), pr(1))?.number)
        assertEquals(2, ownPr(pr(2), null)?.number)
        assertNull(ownPr(null, pr(1)))
    }

    @Test
    fun aSubtaskOfASettledTaskSharesThePrOfTheTaskThatAdoptedIt() {
        // A → B → C with B settled: C hangs under A, so A's PR is the one it shares.
        val a = SessionItem("a", parentSessionId = "bot")
        val b = SessionItem("b", parentSessionId = "a", archived = true)
        val c = SessionItem("c", parentSessionId = "b", adoptedBy = "a")
        val held = listOf(a, b, c).associateBy { it.sessionId }
        val prs = mapOf("a" to pr(1), "b" to pr(1))
        assertNull(ownPrUnder(c, pr(1), held::get) { prs[it.sessionId] })
        assertEquals(2, ownPrUnder(c, pr(2), held::get) { prs[it.sessionId] }?.number)
        // B live again: C hangs under B.
        val live = held + ("b" to b.copy(archived = null))
        assertNull(ownPrUnder(c, pr(1), live::get) { prs[it.sessionId] })
        assertEquals(1, ownPrUnder(c, pr(1), live::get) { if (it.sessionId == "b") pr(3) else prs[it.sessionId] }?.number)
    }

    @Test
    fun subtasksNestUnderAListedParentAndFileAloneOtherwise() {
        val rows = listOf("t" to "bot", "a" to "t", "b" to "t", "deep" to "a", "orphan" to "gone")
        val (top, kids) = nestTasks(rows, { it.first }, { it.second })
        assertEquals(listOf("t", "orphan"), top.map { it.first })
        assertEquals(listOf("a", "b"), kids["t"]?.map { it.first })
        assertEquals(listOf("deep"), kids["a"]?.map { it.first })
    }
}
