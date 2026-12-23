package com.yogesh.dray

import com.yogesh.dray.store.COOL_AFTER_MS
import com.yogesh.dray.store.Prewarm
import com.yogesh.dray.store.REFRESH_MS
import com.yogesh.dray.store.WarmPicks
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.str
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PrewarmTest {
    private val said = mutableListOf<String>()

    private fun picks(cwd: String = "/a", model: String = "haiku", worktree: Boolean = false, server: String = "one") =
        WarmPicks(server, cwd, worktree, jsonOf("harness" to "claude_code", "model" to model))

    private fun TestScope.prewarm() = Prewarm(backgroundScope, { currentTime }) { server, cmd, args ->
        said += listOfNotNull(server, cmd, args["cwd"].str, args["model"].str, "tree".takeIf { args["worktree"].str == "true" || args["worktree"].toString() == "true" }).joinToString(" ")
        error("an old server refuses, and nothing comes of it")
    }

    private fun TestScope.drain(): List<String> { runCurrent(); return said.toList().also { said.clear() } }

    @Test fun `a pick alone warms nothing`() = runTest {
        val p = prewarm()
        p.pick(picks())
        assertEquals(emptyList<String>(), drain())
    }

    @Test fun `typing warms once and lets go a minute after the last key`() = runTest {
        val p = prewarm()
        p.pick(picks())
        p.typed(); p.typed()
        assertEquals(listOf("one prewarm_session /a haiku"), drain())
        advanceTimeBy(REFRESH_MS + 1)
        p.typed()
        assertEquals(listOf("one prewarm_session /a haiku"), drain())
        advanceTimeBy(COOL_AFTER_MS - 1)
        assertEquals(emptyList<String>(), drain())
        advanceTimeBy(2)
        assertEquals(listOf("one drop_prewarm /a"), drain())
    }

    @Test fun `a new pick moves the warm agent, and another server's lets the old one go`() = runTest {
        val p = prewarm()
        p.pick(picks())
        p.typed(); drain()
        p.pick(picks(model = "opus"))
        assertEquals(listOf("one prewarm_session /a opus"), drain())
        p.pick(picks(model = "opus", server = "two"))
        assertEquals(listOf("one drop_prewarm /a", "two prewarm_session /a opus"), drain())
    }

    @Test fun `picks read after the first key still warm`() = runTest {
        val p = prewarm()
        p.typed()
        assertEquals(emptyList<String>(), drain())
        p.pick(picks())
        assertEquals(listOf("one prewarm_session /a haiku"), drain())
    }

    @Test fun `a worktree task holds nothing to drop`() = runTest {
        val p = prewarm()
        p.pick(picks(worktree = true))
        p.typed()
        assertEquals(listOf("one prewarm_session /a haiku tree"), drain())
        advanceTimeBy(COOL_AFTER_MS + 1)
        assertEquals(emptyList<String>(), drain())
    }

    @Test fun `dictation holds it warm to the end and a minute more`() = runTest {
        val p = prewarm()
        p.pick(picks())
        p.dictating(true)
        assertEquals(listOf("one prewarm_session /a haiku"), drain())
        advanceTimeBy(REFRESH_MS * 4 + 1)
        assertEquals(List(4) { "one prewarm_session /a haiku" }, drain())
        p.dictating(false)
        advanceTimeBy(COOL_AFTER_MS + 1)
        assertEquals(listOf("one drop_prewarm /a"), drain())
    }

    @Test fun `a sent task takes the agent, so nothing drops it`() = runTest {
        val p = prewarm()
        p.pick(picks())
        p.typed(); drain()
        p.taken()
        p.pick(null)
        advanceTimeBy(COOL_AFTER_MS * 2)
        assertEquals(emptyList<String>(), drain())
    }

    @Test fun `leaving the dock lets it go once cool`() = runTest {
        val p = prewarm()
        p.pick(picks())
        p.typed(); drain()
        p.pick(null)
        assertEquals(emptyList<String>(), drain())
        advanceTimeBy(COOL_AFTER_MS + 1)
        assertEquals(listOf("one drop_prewarm /a"), drain())
    }
}
