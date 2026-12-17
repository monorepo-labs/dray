package com.yogesh.dray.store

import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.wire.PromptSuggestion
import com.yogesh.dray.wire.StatusEvent
import com.yogesh.dray.wire.decodeList
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.get
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull

// Prompt suggestions (#1894), the desktop's promptSuggestions.ts. The server holds each session's
// latest in `live_state` under the same rule kept here: the session going `in_progress` retires it.

/** The suggestion frames, applied to `held`. Pure, so a test drives it with a plain map. */
fun suggestionFrame(held: MutableMap<SessionKey, String>, server: String, name: String, payload: JsonElement?) {
    when (name) {
        "prompt_suggestion" -> decodeOrNull<PromptSuggestion>(payload)?.let { held[SessionKey(server, it.sessionId)] = it.text }
        // A server from before #1894 sends no list, and makes no suggestions either.
        "live_state" -> {
            held.keys.removeAll { it.server == server }
            for (s in decodeList<PromptSuggestion>(payload["suggestions"])) held[SessionKey(server, s.sessionId)] = s.text
        }
        "session_status" -> decodeOrNull<StatusEvent>(payload)?.let { s ->
            if (s.status == "in_progress") held.remove(SessionKey(server, s.sessionId))
        }
        // Switched off in the desktop's Settings: what that server sent goes.
        "prompt_suggestions_changed" ->
            if ((payload as? JsonPrimitive)?.booleanOrNull == false) held.keys.removeAll { it.server == server }
    }
}

internal fun Store.suggestionFrame(server: String, name: String, payload: JsonElement?) =
    suggestionFrame(suggestions, server, name, payload)
