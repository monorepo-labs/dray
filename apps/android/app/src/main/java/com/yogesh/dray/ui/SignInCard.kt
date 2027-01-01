package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Login
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.yogesh.dray.model.SIGN_IN_COPIED_MS
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.SignInOpener
import com.yogesh.dray.model.signInHost
import com.yogesh.dray.model.signInReply
import com.yogesh.dray.wire.SecretRequest
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// SignInRequest.tsx restated for the phone, on SecretCard's frame and controls. docs/secrets.md holds the rules.

private enum class SignInAnswer { Done, Send, Decline }

/**
 * An agent asking the reader to sign in somewhere with `dray secret signin`: the secret card's
 * frame, with Open and Done in place of a field. A device code shows big in a tile, copied by a tap
 * on it or Copy; a page that shows a code to paste back gets two steps instead, Open then paste and
 * Send. A pasted code lives in plain `remember` and is cleared once sent, as a secret's value is.
 */
@Composable
fun SignInCard(key: SessionKey, request: SecretRequest, asker: SecretParty?, modifier: Modifier = Modifier) {
    val signIn = request.signIn ?: return
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val uri = LocalUriHandler.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val url = request.url.orEmpty()
    val host = signInHost(url)
    var pasted by remember { mutableStateOf("") }
    var sending by remember { mutableStateOf<SignInAnswer?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var copied by remember { mutableStateOf(false) }
    var copies by remember { mutableIntStateOf(0) }
    val opener = remember { SignInOpener(scope) }
    val busy = sending != null

    LaunchedEffect(copies) {
        delay(SIGN_IN_COPIED_MS)
        copied = false
    }

    fun send(answer: SignInAnswer) {
        val code = pasted.trim()
        if (busy || (answer == SignInAnswer.Send && code.isEmpty())) return
        sending = answer
        error = null
        scope.launch {
            try {
                val reply = signInReply(request.requestId, done = answer == SignInAnswer.Done, code = code.takeIf { answer == SignInAnswer.Send })
                store.answerSecrets(key, listOf(reply))
                pasted = ""
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            } catch (e: Exception) {
                error = e.message ?: "Couldn't answer"
                sending = null
            }
        }
    }

    // The system browser: the phone has no session browser for the agent to drive.
    fun open() {
        runCatching { uri.openUri(url) }.onFailure { error = "Couldn't open $host" }
    }

    fun copy(code: String): Boolean {
        runCatching { context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("code", code)) }
            .onFailure { return false }
        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        copied = true
        copies++
        return true
    }

    val decline = @Composable { CloseTarget("Decline", enabled = !busy) { send(SignInAnswer.Decline) } }
    val shape = RoundedCornerShape(Dray.Radius.group)

    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Dray.well)
            .border(1.dp, Dray.hairline, shape)
            // The steps tile sits 4dp off the card's foot as off its sides.
            .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = if (signIn.paste) 4.dp else 16.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            asker?.let { AskerRow(it, decline) }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(verticalAlignment = Alignment.Top) {
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(
                            Modifier.size(KEY_TILE).clip(RoundedCornerShape(Dray.Radius.sm)).background(Dray.raised),
                            contentAlignment = Alignment.Center,
                        ) { Icon(Icons.AutoMirrored.Filled.Login, null, Modifier.size(16.dp), tint = Dray.text) }
                        Text(
                            "Sign in to ${signIn.service}",
                            Modifier.padding(top = (KEY_TILE - 20.dp) / 2),
                            style = Dray.Font.subhead.copy(fontWeight = FontWeight.SemiBold),
                        )
                    }
                    if (asker == null) Box(Modifier.rideLine(KEY_TILE)) { decline() }
                }
                if (request.reason.isNotBlank()) Text(request.reason, style = Dray.Font.subhead.copy(color = Dray.secondary))
            }
        }

        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            // Open over Done, each the card's width: the host is the agent's to name, so it shows
            // whole, wrapping rather than cut, and a long subdomain can't hide the site.
            val actions = @Composable {
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SoftButton("Open $host", enabled = !busy, Modifier.fillMaxWidth(), copied = opener.copied) {
                        opener.press(signIn.code?.let { { copy(it) } }, ::open)
                    }
                    FilledButton(
                        if (sending == SignInAnswer.Done) "Done…" else "Done",
                        enabled = !busy,
                        modifier = Modifier.fillMaxWidth(),
                        icon = { Icon(Icons.Filled.Check, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
                    ) { send(SignInAnswer.Done) }
                }
            }
            val code = signIn.code
            when {
                signIn.paste -> Column(Modifier.fillMaxWidth().bleed(12.dp).clip(RoundedCornerShape(TILE_RADIUS)).background(secretTileFill)) {
                    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Step(1)
                        Text(host, Modifier.weight(1f), style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                        SoftButton("Open", enabled = !busy) { open() }
                    }
                    Box(Modifier.fillMaxWidth().height(1.dp).background(Dray.well))
                    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Step(2)
                        Box(
                            Modifier.weight(1f).height(CONTROL).clip(controlShape).background(Dray.well).padding(horizontal = 12.dp),
                            contentAlignment = Alignment.CenterStart,
                        ) {
                            if (pasted.isEmpty()) Text("Paste the code", style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 1)
                            HoldField(
                                pasted, { pasted = it; error = null },
                                Modifier.fillMaxWidth().semantics { contentDescription = "Code from ${signIn.service}" },
                                busy = busy,
                                textStyle = Dray.Font.subhead,
                                // Hidden like a secret's value: it signs the agent in, so it must not show in a screen share.
                                visualTransformation = PasswordVisualTransformation(),
                                keyboardOptions = KeyboardOptions(
                                    capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                                    keyboardType = KeyboardType.Password, imeAction = ImeAction.Send,
                                ),
                                keyboardActions = KeyboardActions(onSend = { send(SignInAnswer.Send) }),
                            )
                        }
                        FilledButton(
                            if (sending == SignInAnswer.Send) "Sending…" else "Send",
                            enabled = !busy && pasted.isNotBlank(),
                            icon = { Icon(Icons.Filled.Check, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
                        ) { send(SignInAnswer.Send) }
                    }
                }
                code != null -> {
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(TILE_RADIUS)).background(secretTileFill).padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        // Holds the code centred against Copy on the other side.
                        Spacer(Modifier.size(CONTROL))
                        Text(
                            code,
                            Modifier.weight(1f).clip(RoundedCornerShape(Dray.Radius.sm)).clickable { copy(code) }
                                .semantics { contentDescription = "Copy $code" },
                            style = Dray.Font.title.copy(
                                fontWeight = FontWeight.Medium, letterSpacing = 0.06.em, fontFeatureSettings = "tnum",
                                textAlign = TextAlign.Center, lineHeight = 28.sp,
                            ),
                        )
                        Box(
                            Modifier.size(CONTROL).clip(controlShape).background(Dray.raised).clickable { copy(code) }
                                .semantics { contentDescription = if (copied) "Copied" else "Copy" },
                            contentAlignment = Alignment.Center,
                        ) { Icon(if (copied) Icons.Filled.Check else Icons.Filled.ContentCopy, null, Modifier.size(18.dp), tint = Dray.text) }
                    }
                    actions()
                }
                else -> actions()
            }
            error?.let { CardError(it, if (signIn.paste) Modifier.padding(bottom = 12.dp) else Modifier) }
        }
    }
}

/**
 * The card's grey button, beside FilledButton's light one: Open. Grows past 40dp to wrap a long
 * host. `copied` has it say the code is, over its own label, which holds its size.
 */
@Composable
private fun SoftButton(label: String, enabled: Boolean, modifier: Modifier = Modifier, copied: Boolean = false, onClick: () -> Unit) {
    Box(
        modifier.heightIn(min = CONTROL).clip(controlShape).background(Dray.raised).clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        contentAlignment = Alignment.Center,
    ) {
        SoftLabel(Icons.AutoMirrored.Filled.OpenInNew, label, if (copied) Modifier.alpha(0f).clearAndSetSemantics {} else Modifier)
        if (copied) SoftLabel(Icons.Filled.Check, "Code copied")
    }
}

@Composable
private fun SoftLabel(icon: ImageVector, label: String, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Icon(icon, null, Modifier.size(18.dp), tint = Dray.text)
        Text(label, Modifier.weight(1f, fill = false), style = Dray.Font.pill.copy(textAlign = TextAlign.Center))
    }
}

/** A step's number on the paste tile: greys, no white. */
@Composable
private fun Step(n: Int) {
    Box(Modifier.size(20.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.08f)), contentAlignment = Alignment.Center) {
        Text("$n", style = Dray.Font.footnoteStrong.copy(fontSize = 12.sp, lineHeight = 16.sp, color = Dray.secondary))
    }
}

/** Runs `by` past the card's padding on each side, so a tile sits nearly the card's width. */
private fun Modifier.bleed(by: Dp) = layout { m, c ->
    val out = by.roundToPx()
    val p = m.measure(c.copy(minWidth = c.maxWidth + out * 2, maxWidth = c.maxWidth + out * 2))
    layout(c.maxWidth, p.height) { p.place(-out, 0) }
}
