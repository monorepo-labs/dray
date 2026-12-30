package com.yogesh.dray.model

import com.yogesh.dray.wire.PrMark
import com.yogesh.dray.wire.SessionItem

// crew.ts's `kidsByParent` and `treeParent` (#2005), restated: a task another task started is its subtask.

/** A session's unsettled children: how many, and whether one is mid-turn. Direct children alone, so each level answers for its own. */
data class Kids(val count: Int, val working: Boolean)

/** The session `item` hangs under: its parent while that is live, else the one that adopted it when the parent was settled. */
fun treeParent(item: SessionItem, live: Set<String>): String? = treeParent(item) { it in live }

/** [treeParent], asking `live` one id at a time rather than building the set. */
fun treeParent(item: SessionItem, live: (String) -> Boolean): String? {
    val p = item.parentSessionId
    return if (p != null && live(p)) p else item.adoptedBy ?: p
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
 * `still` names a child not working whatever its status says: it asks, or its server is down.
 */
fun kidsByParent(list: Collection<Entry>, still: (SessionKey) -> Boolean, only: (SessionItem) -> Boolean = { true }): Map<String, Kids> {
    val out = mutableMapOf<String, Kids>()
    for ((e, parent) in children(list)) {
        if (!only(e.item)) continue
        val working = e.item.busy && !still(e.key)
        val at = out[parent] ?: Kids(0, false)
        out[parent] = Kids(at.count + 1, at.working || working)
    }
    return out
}

/** A session's direct unsettled subtasks, newest started first: the Subtasks card's rows. */
fun subtasksOf(list: Collection<Entry>, parent: String): List<Entry> =
    children(list).filter { it.second == parent }.map { it.first }.sortedByDescending { it.item.created ?: it.item.modified }

/**
 * The PR a task answers for, crew.ts's `ownPr`: none for a subtask on its parent's branch, whose PR
 * the parent's row carries, so no second mark, Merge or card. Matched by the PR itself.
 */
fun ownPr(pr: PrMark?, parentPr: PrMark?): PrMark? =
    if (pr != null && parentPr != null && pr.url == parentPr.url && pr.number == parentPr.number) null else pr

/**
 * [ownPr] against the task `item` hangs under now ([treeParent]): with its own parent settled, the
 * one that adopted it, which is the row the Tasks sheet draws it under. `held` answers a session by
 * id, settled ones included; a settled parent carries no row, so the subtask keeps its PR then.
 */
fun ownPrUnder(item: SessionItem, pr: PrMark?, held: (String) -> SessionItem?, prOf: (SessionItem) -> PrMark?): PrMark? {
    if (pr == null) return null
    val parent = treeParent(item) { held(it)?.let { p -> p.archived != true } == true }
        ?.takeIf { it != item.sessionId }?.let(held)?.takeIf { it.archived != true } ?: return pr
    return ownPr(pr, prOf(parent))
}

/**
 * A bot's Tasks list with each subtask under its parent, TasksPanel.tsx's `nestRows`: `top` in the
 * given order, `kids` by parent id. A subtask whose parent is not listed files as a task.
 */
fun <T> nestTasks(tasks: List<T>, id: (T) -> String, parent: (T) -> String?): Pair<List<T>, Map<String, List<T>>> {
    val listed = tasks.map(id).toSet()
    val top = mutableListOf<T>()
    val kids = mutableMapOf<String, MutableList<T>>()
    for (t in tasks) {
        val p = parent(t)?.takeIf { it in listed && it != id(t) }
        if (p == null) top += t else kids.getOrPut(p) { mutableListOf() } += t
    }
    return top to kids
}

/** Subtasks a task shows before "Show all N", bot-tasks' `SUBTASKS_SHOWN`. */
const val SUBTASKS_SHOWN = 3

/** A line of a bot's Tasks list. `guides` says, per level above, whether that ancestor's rail carries on below; `depth` is how many there are. */
sealed interface TaskLine<out T> {
    val guides: List<Boolean>
    val depth: Int get() = guides.size

    /** `opens`: lines of its own follow it. */
    data class Task<T>(val task: T, override val guides: List<Boolean>, val opens: Boolean) : TaskLine<T>

    /**
     * Last under a task with more than [SUBTASKS_SHOWN] subtasks: "Show all `total`", or "Show less"
     * once `open`. `working`: one it hides is, or something under it.
     */
    data class Fold(val parent: String, override val guides: List<Boolean>, val total: Int, val open: Boolean, val working: Boolean) : TaskLine<Nothing>
}

/** `task`, then its subtasks at any depth, each past the first few behind a [TaskLine.Fold]: bot-tasks' `draw`. */
fun <T> taskLines(task: T, kids: Map<String, List<T>>, id: (T) -> String, open: (String) -> Boolean, working: (T) -> Boolean): List<TaskLine<T>> {
    val out = mutableListOf<TaskLine<T>>()
    // `seen` ends a loop of parents, which the server should never send.
    fun under(t: T, seen: Set<String>) = kids[id(t)].orEmpty().filter { id(it) !in seen }
    fun works(t: T, seen: Set<String>): Boolean = working(t) || under(t, seen).any { works(it, seen + id(it)) }
    fun draw(t: T, guides: List<Boolean>, seen: Set<String>) {
        val under = under(t, seen)
        out += TaskLine.Task(t, guides, opens = under.isNotEmpty())
        val rest = under.drop(SUBTASKS_SHOWN)
        val all = open(id(t))
        val shown = if (all) under else under.take(SUBTASKS_SHOWN)
        shown.forEachIndexed { i, kid -> draw(kid, guides + (rest.isNotEmpty() || i < shown.lastIndex), seen + id(kid)) }
        if (rest.isNotEmpty()) out += TaskLine.Fold(id(t), guides + false, under.size, all, !all && rest.any { works(it, seen + id(it)) })
    }
    draw(task, emptyList(), setOf(id(task)))
    return out
}
