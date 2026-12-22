package com.yogesh.dray

import com.yogesh.dray.model.CARD_EXPECT_MS
import com.yogesh.dray.model.CARD_SETTLE_MS
import com.yogesh.dray.model.cardDue
import com.yogesh.dray.model.readyForCard
import com.yogesh.dray.model.turnEnded
import com.yogesh.dray.model.watchPr
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

// The desktop's autoMergeCard.test.ts, restated.
class AutoMergeCardTest {
    private val base = PrMark(
        number = 7, headRefName = "b", state = "OPEN", url = "u", mergeable = "MERGEABLE",
        mergeStateStatus = "CLEAN", headOid = "a1", checkCount = 2,
    )

    @Test fun takesGitHubsCleanVerdict() {
        assertTrue(readyForCard(base))
        assertTrue(readyForCard(base.copy(reviewDecision = "APPROVED")))
        for (s in listOf("BLOCKED", "BEHIND", "UNSTABLE", "DIRTY", "UNKNOWN", "HAS_HOOKS")) assertFalse(s, readyForCard(base.copy(mergeStateStatus = s)))
        assertFalse(readyForCard(base.copy(checksState = "RUNNING")))
        assertFalse(readyForCard(base.copy(isDraft = true)))
        assertFalse(readyForCard(base.copy(state = "MERGED")))
    }

    @Test fun holdsACleanReadTakenAsAPushLands() {
        val first = base.copy(checkCount = 0)
        assertFalse(cardDue(first, watchPr(null, first, 1_000), 1_000))
    }

    @Test fun postsOnceReadyHoldsASettleWindowLater() {
        val watch = watchPr(null, base, 0)
        assertFalse(cardDue(base, watchPr(watch, base, CARD_SETTLE_MS - 1), CARD_SETTLE_MS - 1))
        assertTrue(cardDue(base, watchPr(watch, base, CARD_SETTLE_MS), CARD_SETTLE_MS))
    }

    @Test fun restartsTheWaitOnAPushExpectingTheLastTipsChecks() {
        var watch = watchPr(null, base.copy(checkCount = 3, checksState = "FAILING"), 0)
        val pushed = base.copy(headOid = "b2", checkCount = 1)
        watch = watchPr(watch, pushed, 100_000)
        assertEquals("b2", watch.head)
        assertEquals(100_000L, watch.since)
        assertEquals(3, watch.expected)
        assertFalse(cardDue(pushed, watchPr(watch, pushed, 200_000), 200_000))
        val full = base.copy(headOid = "b2", checkCount = 3)
        assertTrue(cardDue(full, watchPr(watch, full, 200_000), 200_000))
        // A check that never comes is given up on.
        assertTrue(cardDue(pushed, watch, 100_000 + CARD_EXPECT_MS))
    }

    @Test fun settlesNoCiAndAServerTooOldToNameTheTip() {
        val bare = base.copy(checkCount = 0)
        assertTrue(cardDue(bare, watchPr(null, bare, 0), CARD_SETTLE_MS))
        val old = base.copy(headOid = null, checkCount = null)
        val watch = watchPr(null, old, 0)
        assertTrue(cardDue(old, watchPr(watch, old, CARD_SETTLE_MS), CARD_SETTLE_MS))
    }

    @Test fun holdsTheCardWhileMidTurnOrOnAReadFromBeforeTheTurnEnded() {
        val at = 1_000_000L
        assertFalse(turnEnded("in_progress", at, at + 60_000))
        assertFalse(turnEnded("completed", at, at - 1))
        assertTrue(turnEnded("completed", at, at))
        assertTrue(turnEnded("idle", at, at + 30_000))
    }

    @Test fun readsAutoMergeOffTheBotList() {
        val bots = decodeList<Bot>(wireJson.parseToJsonElement(
            """[{"id":"a","name":"A","path":"/a","autoMerge":true},{"id":"b","name":"B","path":"/b"}]""",
        ))
        assertEquals(true, bots[0].autoMerge)
        assertNull(bots[1].autoMerge)
    }
}
