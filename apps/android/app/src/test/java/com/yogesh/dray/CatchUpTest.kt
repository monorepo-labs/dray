package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.inflate
import com.yogesh.dray.store.catchUpOrder
import okio.ByteString
import okio.ByteString.Companion.encodeUtf8
import okio.ByteString.Companion.toByteString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.zip.Deflater

class CatchUpTest {
    private fun raw(text: String): ByteString {
        val d = Deflater(3, true)
        d.setInput(text.toByteArray())
        d.finish()
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(1024)
        while (!d.finished()) out.write(buf, 0, d.deflate(buf))
        d.end()
        return out.toByteArray().toByteString()
    }

    @Test fun `the chat on screen is read first, then the newest moved`() {
        val (a, b, c, d) = listOf("a", "b", "c", "d").map { SessionKey("s", it) }
        val at = mapOf(a to "2026-01-01", b to "2026-01-03", c to "2026-01-02")
        assertEquals(listOf(c, b, a, d), catchUpOrder(setOf(a, b, c, d), c, at::get))
        assertEquals(listOf(b, c, a, d), catchUpOrder(setOf(a, b, c, d), null, at::get))
    }

    @Test fun `a packed frame reads back whole`() {
        val text = """{"id":1,"ok":"${"héllo ".repeat(40_000)}"}"""
        assertEquals(text, inflate(raw(text)))
    }

    @Test fun `a frame that is not deflate, is cut short or is too large is skipped`() {
        assertNull(inflate("not deflate".encodeUtf8()))
        val packed = raw("words ".repeat(20_000))
        assertNull(inflate(packed.substring(0, packed.size / 2)))
        assertNull(inflate(packed, limit = 50_000))
    }
}
