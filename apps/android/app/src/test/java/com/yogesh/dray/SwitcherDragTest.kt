package com.yogesh.dray

import com.yogesh.dray.ui.SwitcherDrag
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A released drag in the chat switcher moves one card when ordinary, more the further or faster it went (#2117). */
class SwitcherDragTest {
    /** A phone's card travel in dp: 412 wide, cards 6% apart, scaled to 0.76. */
    private val pitch = 412f * 1.06f * 0.76f

    private fun steps(t: Float, v: Float) = SwitcherDrag.steps(t, v, pitch)

    @Test fun nudgeStays() {
        assertEquals(0, steps(-40f, -100f))
        assertEquals(0, steps(30f, 200f))
    }

    @Test fun ordinarySwipeMovesOne() {
        assertEquals(1, steps(-120f, -900f))
        assertEquals(1, steps(-180f, -1400f))
        assertEquals("a short quick flick", 1, steps(-60f, -1200f))
        assertEquals("a slow drag past a quarter card", 1, steps(-150f, -200f))
        assertEquals("back the other way", -1, steps(140f, 1000f))
    }

    @Test fun harderSwipeSkipsMore() {
        assertEquals(2, steps(-150f, -2800f))
        assertEquals(3, steps(-150f, -3800f))
        assertEquals(5, steps(-150f, -5000f))
        assertEquals(-3, steps(150f, 3800f))
        // Further alone does it too: most of the screen, slowly.
        assertEquals(2, steps(-360f, -200f))
        var last = 0
        for (v in 0..8000 step 250) {
            val n = steps(-150f, -v.toFloat())
            assertTrue("fewer cards at $v dp/s", n >= last)
            last = n
        }
        last = 0
        for (t in 0..800 step 20) {
            val n = steps(-t.toFloat(), -400f)
            assertTrue("fewer cards at $t dp", n >= last)
            last = n
        }
    }

    @Test fun pulledBackStays() {
        assertEquals(0, steps(-200f, 800f))
        assertEquals(0, steps(200f, -800f))
    }

    @Test fun flickFromStartFollowsSpeed() {
        assertEquals("a flick left that wobbled right first", 1, steps(20f, -1500f))
    }

    @Test fun followResistsThenTracks() {
        assertEquals(0f, SwitcherDrag.follow(0f), 0f)
        assertTrue("barely moves at first", SwitcherDrag.follow(10f) < 2f)
        assertEquals(-200f + 28f, SwitcherDrag.follow(-200f), 0.001f)
        // Continuous at the ramp, and symmetric.
        assertEquals(28f, SwitcherDrag.follow(56f), 0.001f)
        assertEquals(-SwitcherDrag.follow(30f), SwitcherDrag.follow(-30f), 0f)
    }

    @Test fun bandNeverPassesSpan() {
        assertTrue(SwitcherDrag.band(5000f, 412f) < 412f)
        assertTrue(SwitcherDrag.band(100f, 412f) < 100f)
        assertEquals(-SwitcherDrag.band(100f, 412f), SwitcherDrag.band(-100f, 412f), 0f)
    }
}
