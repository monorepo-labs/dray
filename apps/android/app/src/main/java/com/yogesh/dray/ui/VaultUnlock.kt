package com.yogesh.dray.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.LockOpen
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.passphraseProblem
import com.yogesh.dray.model.wrongPassphrase
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.wire.VaultUnlockRequest
import kotlinx.coroutines.launch

// VaultUnlock.tsx and the secret card's passphrase rows, restated for the phone. docs/secrets.md holds the rules.

/** A masked passphrase field on the secret card's 40dp control, a lock leading it and a red mark where it was wrong. */
@Composable
internal fun PassphraseField(
    value: String,
    change: (String) -> Unit,
    prompt: String,
    modifier: Modifier = Modifier,
    label: String = prompt,
    lock: Boolean = true,
    wrong: Boolean = false,
    enabled: Boolean = true,
    ime: ImeAction = ImeAction.Send,
    done: () -> Unit = {},
) {
    val focus = LocalFocusManager.current
    Row(
        modifier.height(CONTROL).clip(controlShape).background(fieldFill)
            .then(if (wrong) Modifier.border(1.dp, Dray.destructive, controlShape) else Modifier)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (lock) Icon(Icons.Filled.Lock, null, Modifier.size(16.dp), tint = Dray.secondary)
        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
            if (value.isEmpty()) Text(prompt, style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicTextField(
                value, change,
                Modifier.fillMaxWidth().semantics { contentDescription = label },
                enabled = enabled,
                singleLine = true,
                textStyle = Dray.Font.subhead,
                cursorBrush = SolidColor(Dray.text),
                // As a secret's value: a password keyboard learns nothing, and no autofill hint is given.
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                    keyboardType = KeyboardType.Password, imeAction = ime,
                ),
                keyboardActions = KeyboardActions(onSend = { done() }, onNext = { focus.moveFocus(FocusDirection.Down) }),
            )
        }
        if (wrong) Icon(Icons.Filled.Error, "Wrong passphrase", Modifier.size(18.dp), tint = Dray.destructive)
    }
}

/** A first passphrase and its repeat, one over the other for a phone's width, `after` beside the repeat. */
@Composable
internal fun NewPassphrase(
    passphrase: String,
    repeat: String,
    enabled: Boolean,
    change: (passphrase: String, repeat: String) -> Unit,
    done: () -> Unit,
    after: (@Composable RowScope.() -> Unit)? = null,
) {
    val problem = passphraseProblem(passphrase, repeat)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        PassphraseField(passphrase, { change(it, repeat) }, "New passphrase", Modifier.fillMaxWidth(), label = "New vault passphrase", enabled = enabled, ime = ImeAction.Next)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PassphraseField(
                repeat, { change(passphrase, it) }, "Repeat", Modifier.weight(1f), label = "Repeat passphrase",
                wrong = repeat.isNotEmpty() && passphrase != repeat, enabled = enabled, done = done,
            )
            after?.invoke(this)
        }
        if (repeat.isNotEmpty() && problem != null) Text(problem, style = Dray.Font.footnote.copy(color = Dray.secondary))
    }
}

/**
 * The fields and button that unlock `server`'s vault, or set its first passphrase where it has none.
 * A vault the OS keystore keeps takes none: its button asks the keystore again.
 */
@Composable
fun UnlockVaultForm(server: String, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val vault = store.vaults[server]
    val setting = vault?.unset == true
    val keystore = vault?.takesPassphrase == false
    var passphrase by remember { mutableStateOf("") }
    var repeat by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val ready = when {
        keystore -> true
        setting -> passphraseProblem(passphrase, repeat) == null
        else -> passphrase.isNotEmpty()
    }

    fun submit() {
        if (!ready || busy) return
        busy = true
        error = null
        scope.launch {
            try {
                store.unlockVault(server, if (keystore) "" else passphrase)
                passphrase = ""
                repeat = ""
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            } catch (e: Exception) {
                error = e.message ?: "Couldn't unlock it"
            }
            busy = false
        }
    }

    val button = @Composable {
        FilledButton(
            if (setting) (if (busy) "Setting…" else "Set passphrase") else if (busy) "Unlocking…" else "Unlock",
            enabled = ready && !busy,
            icon = { Icon(Icons.Filled.LockOpen, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
        ) { submit() }
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when {
            keystore -> button()
            setting -> {
                NewPassphrase(passphrase, repeat, !busy, { p, r -> passphrase = p; repeat = r; error = null }, ::submit)
                button()
            }
            else -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                PassphraseField(
                    passphrase, { passphrase = it; error = null }, "Vault passphrase", Modifier.weight(1f),
                    wrong = wrongPassphrase(error), enabled = !busy, done = ::submit,
                )
                button()
            }
        }
        error?.let { Text(sentence(it), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
    }
}

/** A connected server's locked vault and what unlocks it, on its page and over its secrets. Nothing otherwise. */
@Composable
internal fun VaultLockedCard(server: String, fill: Color) {
    val store = LocalStore.current
    if (store.serverState[server] != ConnState.Connected || store.vaults[server]?.locked != true) return
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.group)).background(fill).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(Icons.Filled.Lock, null, Modifier.size(18.dp), tint = Dray.text)
            Text("Vault locked", style = Dray.Font.body)
        }
        UnlockVaultForm(server)
    }
}

/**
 * An agent asked for a secret while its machine's vault was locked. Unlocking closes the card and
 * the ask goes ahead. A server today draws the secret card instead; one an older build left still shows.
 */
@Composable
fun VaultUnlockCard(key: SessionKey, request: VaultUnlockRequest, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val shape = RoundedCornerShape(Dray.Radius.group)
    Column(
        modifier.fillMaxWidth().clip(shape).background(Dray.well).border(1.dp, Dray.hairline, shape)
            .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(
                    Modifier.size(KEY_TILE).clip(RoundedCornerShape(Dray.Radius.sm)).background(Dray.raised),
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Filled.Lock, null, Modifier.size(16.dp), tint = Dray.text) }
                Text(
                    if (store.vaults[key.server]?.unset == true) "Set vault passphrase" else "Unlock vault",
                    Modifier.weight(1f), style = Dray.Font.subhead.copy(fontWeight = FontWeight.SemiBold), maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
                Text(store.name(key.server), Modifier.widthIn(max = 160.dp), style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (request.names.isNotEmpty()) Text(request.names.joinToString(", "), style = Dray.Font.subhead.copy(color = Dray.secondary))
        }
        UnlockVaultForm(key.server)
    }
}
