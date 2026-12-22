package com.yogesh.dray.model

import com.yogesh.dray.wire.PrMark

// The desktop's autoMergeCard.ts: when a task's PR is ready for its merge card.

/** How long a new tip waits before its card can go up: checks register on their own schedule after a push. */
const val CARD_SETTLE_MS = 60_000L

/** How long a tip waits for as many checks as an earlier push carried: a path-filtered workflow may never run on it. */
const val CARD_EXPECT_MS = 10 * 60_000L

/** Ready by the repo's own GitHub rules alone: `CLEAN` covers protection, required checks and reviews; nothing may still run. */
fun readyForCard(mark: PrMark): Boolean =
    mark.state == "OPEN" && mark.mergeStateStatus == "CLEAN" && prStatus(mark) == "ready"

/** What the card gate remembers of one open PR between reads. `head` is null from a server too old to say. */
data class CardWatch(val head: String?, val since: Long, val expected: Int, val seen: Int)

/** Folds one read into what the gate remembers. A new tip starts the wait again and expects the checks the last one had. */
fun watchPr(prev: CardWatch?, mark: PrMark, readAt: Long): CardWatch {
    val count = mark.checkCount ?: 0
    if (prev != null && prev.head == mark.headOid) return if (count > prev.seen) prev.copy(seen = count) else prev
    return CardWatch(mark.headOid, readAt, maxOf(prev?.expected ?: 0, prev?.seen ?: 0), count)
}

/**
 * Whether the card can go up on a read asked at `readAt`. `CLEAN` with nothing running is also
 * how a push reads before any check starts, so ready must hold [CARD_SETTLE_MS] after the tip showed.
 */
fun cardDue(mark: PrMark, watch: CardWatch, readAt: Long): Boolean {
    if (!readyForCard(mark)) return false
    val waited = readAt - watch.since
    if (waited < CARD_SETTLE_MS) return false
    return (mark.checkCount ?: 0) >= watch.expected || waited >= CARD_EXPECT_MS
}

/** Whether the task's turn is over, judged on a read asked at `readAt`; `endedAt` is when this phone saw it stop. */
fun turnEnded(status: String, endedAt: Long, readAt: Long): Boolean = status != "in_progress" && readAt >= endedAt
