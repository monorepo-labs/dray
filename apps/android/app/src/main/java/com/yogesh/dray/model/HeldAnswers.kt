package com.yogesh.dray.model

import kotlinx.serialization.json.JsonObject

/**
 * Card answers given while their session's server could not be reached: the card closes at once,
 * and the answer is sent once that server is back. A task gone, or a child that died with its
 * machine, refuses it then, and it is dropped.
 */
class HeldAnswers {
    data class Held(val server: String, val cmd: String, val args: JsonObject, val requestIds: List<String>)

    private val list = mutableListOf<Held>()

    @Synchronized fun hold(held: Held) {
        list += held
    }

    /** Whether `requestId`'s card was answered here and waits: a reconnect must not draw it again. */
    @Synchronized fun has(requestId: String?) = requestId != null && list.any { requestId in it.requestIds }

    @Synchronized private fun of(server: String) = list.filter { it.server == server }

    @Synchronized private fun drop(held: Held) {
        list.remove(held)
    }

    /**
     * Sends `server`'s held answers oldest first. One the server refuses is dropped; one that fails
     * with `up()` false stops the round, kept for the next connect.
     */
    suspend fun flush(server: String, up: () -> Boolean, send: suspend (Held) -> Unit) {
        for (h in of(server)) {
            try {
                send(h)
            } catch (e: Exception) {
                if (!up()) return
            }
            drop(h)
        }
    }
}
