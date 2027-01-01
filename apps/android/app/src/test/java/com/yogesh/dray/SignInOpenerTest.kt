package com.yogesh.dray

import com.yogesh.dray.model.SIGN_IN_COPIED_MS
import com.yogesh.dray.model.SIGN_IN_READ_MS
import com.yogesh.dray.model.SignInOpener
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SignInOpenerTest {
    private var copies = 0
    private var opens = 0
    private val copy = { copies++; true }
    private val open = { opens++; Unit }

    @Test fun `a code is copied and said to be, then the link opens`() = runTest {
        val opener = SignInOpener(this)
        opener.press(copy, open)
        assertTrue(opener.copied)
        advanceTimeBy(SIGN_IN_READ_MS)
        assertEquals(0, opens)
        runCurrent()
        assertEquals(1, opens)
        assertTrue(opener.copied)
        advanceTimeBy(SIGN_IN_COPIED_MS - SIGN_IN_READ_MS)
        assertTrue(opener.copied)
        runCurrent()
        assertFalse(opener.copied)

        opener.press(copy, open)
        advanceUntilIdle()
        assertEquals("it opens again", 2 to 2, copies to opens)
    }

    @Test fun `a second press while it waits does nothing`() = runTest {
        val opener = SignInOpener(this)
        repeat(3) { opener.press(copy, open) }
        advanceUntilIdle()
        assertEquals(1 to 1, copies to opens)
    }

    @Test fun `a copy that fails opens the link at once and says nothing`() = runTest {
        val opener = SignInOpener(this)
        opener.press({ false }, open)
        assertEquals(1, opens)
        assertFalse(opener.copied)
        advanceUntilIdle()
        assertEquals(1, opens)
    }

    @Test fun `with no code the link opens at once`() = runTest {
        val opener = SignInOpener(this)
        repeat(2) { opener.press(null, open) }
        assertEquals(2, opens)
        assertFalse(opener.copied)
    }

    @Test fun `a card gone while it waits opens nothing`() = runTest {
        val card = CoroutineScope(coroutineContext + Job())
        SignInOpener(card).press(copy, open)
        card.cancel()
        advanceUntilIdle()
        assertEquals(0, opens)
    }
}
