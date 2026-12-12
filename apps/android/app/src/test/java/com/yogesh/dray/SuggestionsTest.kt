package com.yogesh.dray

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.store.suggestionFrame
import com.yogesh.dray.wire.wireJson
import org.junit.Assert.assertEquals
import org.junit.Test

/** #1894's frames as `serve.rs` sends them: `prompt_suggestion`, `live_state`'s list, and what retires one. */
class SuggestionsTest {
    private val held = mutableMapOf<SessionKey, String>()
    private fun frame(server: String, name: String, payload: String) =
        suggestionFrame(held, server, name, wireJson.parseToJsonElement(payload))

    @Test fun aSuggestionIsHeldUntilItsSessionRunsAgain() {
        frame("a", "prompt_suggestion", """{"sessionId":"s","text":"run the tests"}""")
        frame("a", "prompt_suggestion", """{"sessionId":"t","text":"commit this"}""")
        frame("a", "session_status", """{"sessionId":"s","status":"completed"}""")
        assertEquals("run the tests", held[SessionKey("a", "s")])
        frame("a", "session_status", """{"sessionId":"s","status":"in_progress"}""")
        assertEquals(mapOf(SessionKey("a", "t") to "commit this"), held)
    }

    @Test fun liveStateReplacesOnlyItsOwnServers() {
        frame("a", "prompt_suggestion", """{"sessionId":"s","text":"stale"}""")
        frame("b", "prompt_suggestion", """{"sessionId":"s","text":"other machine"}""")
        frame("a", "live_state", """{"asks":[],"suggestions":[{"sessionId":"u","text":"open the PR"}]}""")
        assertEquals(mapOf(SessionKey("b", "s") to "other machine", SessionKey("a", "u") to "open the PR"), held)
        // A server from before #1894 sends no list, and holds none.
        frame("b", "live_state", """{"asks":[]}""")
        assertEquals(mapOf(SessionKey("a", "u") to "open the PR"), held)
    }

    @Test fun switchedOffDropsThatServersAlone() {
        frame("a", "prompt_suggestion", """{"sessionId":"s","text":"x"}""")
        frame("b", "prompt_suggestion", """{"sessionId":"s","text":"y"}""")
        frame("a", "prompt_suggestions_changed", "true")
        assertEquals(2, held.size)
        frame("a", "prompt_suggestions_changed", "false")
        assertEquals(mapOf(SessionKey("b", "s") to "y"), held)
    }
}
