package com.yogesh.dray.model

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long a copied code is said to be. */
const val SIGN_IN_COPIED_MS = 1600L

/** How long Open says so before the browser covers it. */
const val SIGN_IN_READ_MS = 700L

/** A sign-in card's Open: a code the card shows is copied first and said to be, then the link opens. */
class SignInOpener(private val scope: CoroutineScope) {
    /** Open says "Code copied". */
    var copied by mutableStateOf(false)
        private set
    private var waiting = false
    private var saying: Job? = null

    /** `copy` is null on a card with no code, and answers whether the code was copied. */
    fun press(copy: (() -> Boolean)?, open: () -> Unit) {
        if (waiting) return
        saying?.cancel()
        copied = copy?.invoke() == true
        if (!copied) return open()
        waiting = true
        saying = scope.launch {
            // Apart, so a browser slow to start doesn't hold the label up.
            launch {
                delay(SIGN_IN_READ_MS)
                waiting = false
                open()
            }
            delay(SIGN_IN_COPIED_MS)
            copied = false
        }
    }
}
