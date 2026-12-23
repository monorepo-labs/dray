package com.yogesh.dray.store

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** How long a warm agent outlives the last keystroke or the end of dictation. Each costs the server ~200MB. */
internal const val COOL_AFTER_MS = 60_000L

/** How often a reader still writing says so: the server drops a warm agent unasked for 90s, for a phone that went away. */
internal const val REFRESH_MS = 30_000L

/** What the next task would start on. A worktree task holds no agent: the server only fetches the commit it starts from. */
data class WarmPicks(val server: String, val cwd: String, val worktree: Boolean, val agent: JsonObject)

/**
 * Has an agent warm by the time a new task is sent, so its first words skip the agent's start-up:
 * prewarm.ts, without the machine it can warm. Typing or dictating warms; a pick alone never does.
 */
class Prewarm(
    private val scope: CoroutineScope,
    private val now: () -> Long = { android.os.SystemClock.elapsedRealtime() },
    private val call: suspend (server: String, cmd: String, args: JsonObject) -> Unit,
) {
    private var picks: WarmPicks? = null
    private var warm: WarmPicks? = null
    private var askedAt = 0L
    private var typedAt: Long? = null
    private var dictating = false
    private var cool: Job? = null
    private var beat: Job? = null

    private val WarmPicks.holdsAgent get() = !worktree

    /** The dock's picks, or null where a task on them can't start warm. An agent held for others moves onto the new ones. */
    fun pick(next: WarmPicks?) {
        if (picks == next) return
        picks = next
        val held = warm
        if (held != null && next != null && (held.holdsAgent != next.holdsAgent || held.server != next.server)) {
            release(held)
            warm = null
        }
        val writing = dictating || typedAt?.let { now() - it < COOL_AFTER_MS } == true
        // Dictation can start before the machine's models are read, so picks landing while writing warm too.
        if (next != null && writing) {
            ask(force = true)
            if (!dictating) coolLater()
        }
    }

    fun typed() {
        typedAt = now()
        if (picks == null) return
        ask()
        if (!dictating) coolLater()
    }

    /** Held warm all through a dictation, the cool-down starting once it ends. */
    fun dictating(on: Boolean) {
        if (on == dictating) return
        dictating = on
        beat?.cancel()
        beat = null
        if (on) {
            cool?.cancel()
            ask()
            beat = scope.launch { while (true) { delay(REFRESH_MS); ask(force = true) } }
        } else {
            typedAt = now()
            if (warm != null) coolLater()
        }
    }

    /** The task was sent, and took the warm agent with it. */
    fun taken() {
        cool?.cancel()
        warm = null
        typedAt = null
    }

    private fun ask(force: Boolean = false) {
        val p = picks ?: return
        if (!force && warm == p && now() - askedAt < REFRESH_MS) return
        warm = p
        askedAt = now()
        send(p.server, "prewarm_session", JsonObject(p.agent + mapOf("cwd" to JsonPrimitive(p.cwd), "worktree" to JsonPrimitive(p.worktree))))
    }

    private fun release(held: WarmPicks) {
        if (held.holdsAgent) send(held.server, "drop_prewarm", JsonObject(mapOf("cwd" to JsonPrimitive(held.cwd))))
    }

    /** A server from before either command answers `unknown command`: nothing is lost but the head start. */
    private fun send(server: String, cmd: String, args: JsonObject) {
        scope.launch { runCatching { call(server, cmd, args) } }
    }

    private fun coolLater() {
        cool?.cancel()
        cool = scope.launch {
            delay((typedAt?.let { it + COOL_AFTER_MS - now() } ?: COOL_AFTER_MS).coerceAtLeast(0))
            warm?.let(::release)
            warm = null
        }
    }
}
