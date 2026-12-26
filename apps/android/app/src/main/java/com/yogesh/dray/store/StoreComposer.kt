package com.yogesh.dray.store

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.wire.DrayError
import com.yogesh.dray.wire.FileMatch
import com.yogesh.dray.wire.Queued
import com.yogesh.dray.wire.SlashCommand
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import kotlinx.coroutines.launch
import java.util.concurrent.ConcurrentHashMap

/**
 * Takes back the newest prompt still queued for a running turn and puts its text in the reply's
 * draft, after whatever is typed there: desktop's `handleCancelQueued`. Null back means the flush
 * won, or the queue died with its child, so the bubble drawn is one the server no longer holds
 * and goes too, unless the server has said what it holds since.
 */
suspend fun Store.cancelQueued(key: SessionKey): Boolean = outlive { takeBack(key) }

private suspend fun Store.takeBack(key: SessionKey): Boolean {
    val moved = queueMoves[key]
    // The server takes back only what a reader typed.
    val waiting = queued[key].orEmpty().filter { it.from == null }
    val held = transcripts[key]?.ids.orEmpty()
    return try {
        val cancelled = decodeOrNull<Queued>(call(key.server, "cancel_queued", jsonOf("sessionId" to key.id)))
        if (cancelled == null) {
            if (queueMoves[key] == moved) queued.remove(key)
            false
        } else {
            queued[key] = queued[key].orEmpty().filter { it.id != cancelled.id }
            putBack(key, cancelled.text, cancelled.attachmentPaths)
            true
        }
    } catch (e: Exception) {
        // The next read says whether the server let go of it.
        if ((e as? DrayError)?.answered != true) lostCalls.takenBack.getOrPut(key) { TakenBack(held) }.let { t ->
            waiting.forEach { t.waiting[it.id] = it }
            t.count++
        }
        lastError = e.message
        false
    }
}

/**
 * The auto-continue's Cancel, and turning it back on. Drawn at once; the server's
 * `session_changed` confirms it, and a failure puts the switch back.
 */
fun Store.setAutoContinue(key: SessionKey, on: Boolean) {
    val was = items[key] ?: return
    setItem(key, was.copy(continueOff = !on))
    scope.launch {
        runCatching { call(key.server, "set_auto_continue", jsonOf("sessionId" to key.id, "on" to on)) }.onFailure {
            lastError = it.message
            items[key]?.let { now -> setItem(key, now.copy(continueOff = was.continueOff)) }
        }
    }
}

/** Kept across screens by server, agent and folder: the server's probe spawns a CLI and takes a second or more. */
private val commandCache = ConcurrentHashMap<String, List<SlashCommand>>()

/** Answered at once where already read, so the picker opens full on a revisit. */
fun cachedSlashCommands(server: String, cwd: String, harness: String): List<SlashCommand>? = commandCache["$server\u0000$harness\u0000$cwd"]

/**
 * The slash commands `harness` offers in `cwd`, or null where the server couldn't say: an
 * unreachable CLI is not one with no commands, so the picker stays shut rather than saying none.
 */
suspend fun Store.slashCommands(server: String, cwd: String, harness: String): List<SlashCommand>? {
    val k = "$server\u0000$harness\u0000$cwd"
    commandCache[k]?.let { return it }
    return runCatching { decodeList<SlashCommand>(call(server, "list_slash_commands", jsonOf("cwd" to cwd, "harness" to harness))) }
        .getOrNull()?.also { commandCache[k] = it }
}

/** Starts the server indexing `cwd`, so the first `@` doesn't wait on the walk. */
fun Store.warmFileIndex(server: String, cwd: String) {
    scope.launch { runCatching { call(server, "warm_file_index", jsonOf("cwd" to cwd)) } }
}

/** Files matching `query` in `cwd`, best first, as many as a phone shows before another letter helps more. */
suspend fun Store.searchFiles(server: String, cwd: String, query: String, limit: Int = 25): List<FileMatch>? =
    runCatching { decodeList<FileMatch>(call(server, "search_files", jsonOf("cwd" to cwd, "query" to query, "limit" to limit))) }.getOrNull()
