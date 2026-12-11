package com.yogesh.dray.model

import com.yogesh.dray.wire.SessionItem

// crew.ts's `kidsByParent` and `treeParent` (#2005), restated: a task another task started is its subtask.

/** A session's unsettled children: how many, and whether one is mid-turn. Direct children alone, so each level answers for its own. */
data class Kids(val count: Int, val working: Boolean)

/** The session `item` hangs under: its parent while that is live, else the one that adopted it when the parent was settled. */
fun treeParent(item: SessionItem, live: Set<String>): String? {
    val p = item.parentSessionId
    return if (p != null && p in live) p else item.adoptedBy ?: p
}

/** The children that count: unsettled, one copy per id, never a routine's run, which is the bot's own scheduled work. */
private fun children(list: Collection<Entry>): List<Pair<Entry, String>> {
    val held = list.filter { it.item.archived != true }.distinctBy { it.item.sessionId }
    val live = held.map { it.item.sessionId }.toSet()
    return held.mapNotNull { e ->
        val parent = treeParent(e.item, live)
        if (parent == null || parent == e.item.sessionId || e.item.routineRun != null) null else e to parent
    }
}

/**
 * Each session's unsettled children, keyed by the id they hang under. `only` narrows which count:
 * the list counts hidden ones alone, since it draws the rest nested under their parent already.
 * A child asking is not working: it stands still on the reader.
 */
fun kidsByParent(list: Collection<Entry>, asking: (SessionKey) -> Boolean, only: (SessionItem) -> Boolean = { true }): Map<String, Kids> {
    val out = mutableMapOf<String, Kids>()
    for ((e, parent) in children(list)) {
        if (!only(e.item)) continue
        val working = e.item.busy && !asking(e.key)
        val at = out[parent] ?: Kids(0, false)
        out[parent] = Kids(at.count + 1, at.working || working)
    }
    return out
}

/** A session's direct unsettled subtasks, newest started first: the Subtasks card's rows. */
fun subtasksOf(list: Collection<Entry>, parent: String): List<Entry> =
    children(list).filter { it.second == parent }.map { it.first }.sortedByDescending { it.item.created ?: it.item.modified }
