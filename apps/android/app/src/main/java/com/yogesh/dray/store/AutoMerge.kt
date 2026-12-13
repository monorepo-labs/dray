package com.yogesh.dray.store

import android.content.Context
import com.yogesh.dray.model.CardWatch
import com.yogesh.dray.model.ProjectKey
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.cardDue
import com.yogesh.dray.model.sessionBranch
import com.yogesh.dray.model.turnEnded
import com.yogesh.dray.model.watchPr
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.LessonDiff
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import kotlinx.coroutines.launch

// The desktop's useAutoMergeCards.ts and the bot actions beside it: Auto merge, delete, a lesson's diff and undo.

/** How long a ready PR whose card could not go up waits before it is tried again. */
private const val CARD_RETRY_MS = 3 * 60_000L

/** What the merge card poster remembers between passes. */
class MergeCardPoster {
    /** PRs whose card is up, by URL. Only saves the call: the server's log is what keeps it to one card. */
    internal val done = mutableSetOf<String>()
    internal val tried = mutableMapOf<String, Long>()
    internal val inFlight = mutableSetOf<String>()
    internal val watches = mutableMapOf<String, CardWatch>()
    /** When this phone saw each task's status or `modified` last move, on its own clock. */
    internal val movedAt = mutableMapOf<SessionKey, Pair<String, Long>>()
    internal var botChats = ""
}

/**
 * Posts a merge card in the chat that started a task once GitHub says its PR can merge and every
 * check it expects has started (`cardDue`), never while the task is mid-turn. State, not
 * transition: a PR that turned ready while the phone was away still gets its card. The server
 * picks the chat and keeps it to one card per PR, so the desktop doing the same is harmless.
 * Runs with the marks poll, every 30s while the app is in front.
 */
suspend fun Store.postMergeCards() {
    val p = botState.mergeCards
    val now = System.currentTimeMillis()
    val live = items.filter { it.value.archived != true }
    // A fresh bot chat holds no card yet.
    val chats = live.filter { (k, v) -> bots[k.server].orEmpty().any { samePath(it.path, v.cwd) } }.keys.map { "${it.server} ${it.id}" }.sorted().joinToString("\n")
    if (chats != p.botChats) { p.done.clear(); p.botChats = chats }

    val ready = mutableSetOf<String>()
    val watched = mutableSetOf<String>()
    val seen = mutableSetOf<SessionKey>()
    for ((key, task) in live) {
        val parent = task.parentSessionId ?: continue
        if (parent == task.sessionId) continue
        val state = "${task.status} ${task.modified}"
        val moved = p.movedAt[key]?.takeIf { it.first == state } ?: (state to now).also { p.movedAt[key] = it }
        seen += key

        val branch = sessionBranch(task.branch, task.worktreeName, task.worktreeRemoved ?: false, null) ?: continue
        val repo = ProjectKey(key.server, task.projectPath)
        // A bot's tasks are hidden, so nothing else reads their repo's marks.
        if (marks[repo] == null) { scope.launch { ensureMarks(key.server, task.projectPath) }; continue }
        val mark = marks[repo]?.get(branch) ?: continue
        val asked = marksAt[repo] ?: continue
        val url = mark.url ?: continue
        if (mark.state != "OPEN") continue
        // A subtask on its parent's branch shares the parent's PR, whose card is the parent's to post.
        if (taskPr(key, task) == null) continue
        val watch = watchPr(p.watches[url], mark, asked).also { p.watches[url] = it }
        watched += url
        if (!turnEnded(task.status, moved.second, asked) || !cardDue(mark, watch, asked) || url in p.done) continue
        ready += url
        if (url in p.inFlight || now - (p.tried[url] ?: 0) < CARD_RETRY_MS) continue

        p.inFlight += url
        p.tried[url] = now
        // The parent's server, or where no list here holds it, each server that could own it until one answers.
        val parentKey = SessionKey(key.server, parent)
        val servers = if (items[parentKey] != null) listOf(key.server)
        else (listOf(key.server) + bots.filter { it.value.isNotEmpty() }.keys).distinct()
        val args = jsonOf("sessionId" to parent, "taskId" to task.sessionId, "number" to mark.number, "url" to url, "branch" to branch)
        scope.launch {
            try {
                for (server in servers) {
                    val chat = runCatching { call(server, "auto_merge_card", args).str }.getOrNull()
                    if (chat != null) { p.done += url; break }
                }
            } finally {
                p.inFlight -= url
            }
        }
    }
    // A PR that stops being ready is tried at once when it comes back.
    p.tried.keys.retainAll(ready)
    p.watches.keys.retainAll(watched)
    p.movedAt.keys.retainAll(seen)
}

/** Lets a bot merge PRs itself, or takes that back: a permission in its agent's settings, written by its server. Throws why it could not. */
suspend fun Store.setBotAutoMerge(server: String, bot: Bot, on: Boolean) {
    call(server, "set_bot_auto_merge", jsonOf("id" to bot.id, "on" to on))
    loadBots(server)
}

/** Deletes a bot: its folder, routines and Library go, and the server settles its open chat itself. Throws why it could not. */
suspend fun Store.deleteBot(server: String, bot: Bot) {
    call(server, "delete_bot", jsonOf("id" to bot.id))
    loadBots(server)
}

/** One lesson's file before and after its commit. Throws why it could not be read. */
suspend fun Store.learnedDiff(key: SessionKey, commit: String, path: String): LessonDiff =
    decodeOrNull<LessonDiff>(call(key.server, "bot_learned_diff", jsonOf("sessionId" to key.id, "commit" to commit, "path" to path)))
        ?: throw com.yogesh.dray.wire.DrayError("The change couldn't be read.")

/** Reverts one file of a lesson's commit; the server logs `learned_undone` and tells the bot. Throws why it could not. */
suspend fun Store.undoLearned(key: SessionKey, commit: String, path: String) {
    call(key.server, "bot_undo_learned", jsonOf("sessionId" to key.id, "commit" to commit, "path" to path))
}

/**
 * The Auto merge strip under a merge card is gone for good on this device once the reader turns
 * Auto merge on there, or picks Don't show again: the desktop's `dray.autoMergeHintHidden`.
 */
object AutoMergeHint {
    private fun prefs(context: Context) = context.getSharedPreferences("bots", Context.MODE_PRIVATE)
    fun hidden(context: Context) = prefs(context).getBoolean("autoMergeHintHidden", false)
    fun hide(context: Context) = prefs(context).edit().putBoolean("autoMergeHintHidden", true).apply()
}
