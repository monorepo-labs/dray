package com.yogesh.dray.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.LockOpen
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathOperation
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Login
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.VerifiedUser
import androidx.compose.material.icons.outlined.Dns
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.Item
import com.yogesh.dray.model.SECRET_SEARCH_AFTER
import com.yogesh.dray.model.SecretField
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.VaultNeed
import com.yogesh.dray.model.matchSecrets
import com.yogesh.dray.model.passphraseProblem
import com.yogesh.dray.model.secretCardReady
import com.yogesh.dray.model.secretReply
import com.yogesh.dray.model.vaultNeed
import com.yogesh.dray.model.wrongPassphrase
import com.yogesh.dray.store.Store
import com.yogesh.dray.wire.Bot
import com.yogesh.dray.wire.SecretAnswer
import com.yogesh.dray.wire.SecretRequest
import com.yogesh.dray.wire.SecretTask
import kotlinx.coroutines.launch

// SecretRequest.tsx and its lines in EventRow.tsx, restated for the phone. docs/secrets.md holds the rules.

/** Opens a chat from anywhere a line names one: a secret's task or bot. */
val LocalOpenSession = staticCompositionLocalOf<((SessionKey) -> Unit)?> { null }

/** Who a card or line names: a task or a bot, its face and name, and its machine where it runs elsewhere. */
data class SecretParty(val seed: String, val bot: Bot?, val title: String, val machine: String?, val key: SessionKey?)

private enum class Answer { Paste, Saved, Decline }

/** The card's buttons and field: one height, the item radius AskCard's rows use. */
internal val CONTROL = 40.dp
/** The title's key sits in a small tile of its own, as Yogesh asked. */
internal val KEY_TILE = 28.dp
internal val controlShape = RoundedCornerShape(Dray.Radius.md)
internal val fieldFill = Color.White.copy(alpha = 0.08f)
/** A grouped card's rows sit on this, 4dp in from the card's 18dp corners. */
internal val TILE_RADIUS = 14.dp
internal val secretTileFill = Color.White.copy(alpha = 0.04f)

/**
 * An agent asking for a token or password with `dray secret request`. The value goes from this
 * field to the server answering, which writes it to an owner-only file and tells the agent the
 * path; it never enters the transcript. It lives in plain `remember`, never saved state, and is
 * cleared once sent.
 *
 * `asker` is set only where the card sits in someone else's chat — a bot's chat drawing its task's
 * ask — since in its own chat the asker is the chat.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SecretCard(key: SessionKey, request: SecretRequest, asker: SecretParty?, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val uri = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    val closest = request.closest
    val saved = request.savedNames
    var pasting by remember { mutableStateOf(closest == null) }
    var pick by remember { mutableStateOf(closest ?: saved.firstOrNull() ?: request.name) }
    var value by remember { mutableStateOf("") }
    var keep by remember { mutableStateOf(false) }
    var auto by remember { mutableStateOf(false) }
    var sending by remember { mutableStateOf<Answer?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var picking by remember { mutableStateOf(false) }
    // The vault's passphrase, or a first one and its repeat. Plain `remember`, as the value is.
    var passphrase by remember { mutableStateOf("") }
    var repeat by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(false) }
    val busy = sending != null
    // Using it without asking keeps a pasted one, so Save reads as on while that is.
    val keeps = keep || auto
    val title = request.label ?: request.name
    val need = vaultNeed(store.vaults[key.server], request.task, SecretField(pasting, pick, keep = keep, auto = auto))
    val passReady = passphraseReady(need, passphrase, repeat)
    // The saved one sits behind a locked vault: its passphrase stands in for Use saved.
    val locked = !pasting && need == VaultNeed.Unlock

    fun send(answer: Answer) {
        val pasted = value.trim()
        if (busy || (answer == Answer.Paste && pasted.isEmpty())) return
        if (answer != Answer.Decline && !passReady) return
        sending = answer
        error = null
        scope.launch {
            try {
                store.answerSecret(
                    key, request.requestId,
                    value = if (answer == Answer.Paste) pasted else null,
                    keep = answer == Answer.Paste && keeps,
                    useSaved = answer == Answer.Saved,
                    always = answer != Answer.Decline && auto,
                    from = if (answer == Answer.Saved) pick else null,
                    passphrase = passphrase.takeIf { answer != Answer.Decline && need != VaultNeed.None },
                )
                value = ""
                passphrase = ""
                repeat = ""
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            } catch (e: Exception) {
                if (answer != Answer.Decline && need == VaultNeed.Unlock && wrongPassphrase(e.message)) wrong = true
                else error = e.message ?: "Couldn't answer"
                sending = null
            }
        }
    }

    val share = @Composable {
        // Full strength while disabled, as Yogesh tuned it: the card's answer is always this.
        FilledButton(
            if (sending == Answer.Paste) "Sharing…" else "Share",
            enabled = !busy && value.isNotBlank() && passReady,
            icon = { Icon(Icons.Filled.VerifiedUser, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
        ) { send(Answer.Paste) }
    }
    val decline = @Composable {
        // A 36dp target riding the title's 20dp line, so it moves nothing around it.
        Box(
            Modifier
                .rideLine(20.dp)
                .size(36.dp)
                .offset(x = 8.dp)
                .clip(CircleShape)
                .clickable(enabled = !busy) { send(Answer.Decline) }
                .semantics { contentDescription = "Decline" },
            contentAlignment = Alignment.Center,
        ) { Icon(Icons.Filled.Close, null, Modifier.size(18.dp), tint = Dray.secondary) }
    }

    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Dray.Radius.group))
                .background(Dray.well)
                .border(1.dp, Dray.hairline, RoundedCornerShape(Dray.Radius.group))
                .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                asker?.let { party ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        val open = LocalOpenSession.current
                        Row(
                            Modifier.weight(1f).clip(RoundedCornerShape(6.dp))
                                .clickable(enabled = party.key != null && open != null) { party.key?.let { open?.invoke(it) } },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            if (party.bot != null) BotFace(party.bot, 18.dp) else BotFace(party.seed, size = 18.dp)
                            Text(party.title, Modifier.weight(1f, fill = false), style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            party.machine?.let { MachineMark(it) }
                        }
                        decline()
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(verticalAlignment = Alignment.Top) {
                        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Box(
                                Modifier.size(KEY_TILE).clip(RoundedCornerShape(Dray.Radius.sm)).background(Dray.raised),
                                contentAlignment = Alignment.Center,
                            ) { Icon(Icons.Filled.Key, null, Modifier.size(16.dp), tint = Dray.text) }
                            // Its first line centred on the tile; a long title wraps under it.
                            Text(title, Modifier.weight(1f, fill = false).padding(top = (KEY_TILE - 20.dp) / 2), style = Dray.Font.subhead.copy(fontWeight = FontWeight.SemiBold))
                            if (locked) Box(Modifier.pullStart(4.dp).height(KEY_TILE), contentAlignment = Alignment.Center) {
                                Icon(Icons.Filled.Lock, "Vault locked", Modifier.size(16.dp), tint = Dray.secondary)
                            }
                        }
                        if (asker == null) Box(Modifier.height(KEY_TILE), contentAlignment = Alignment.Center) { decline() }
                    }
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        if (request.reason.isNotBlank()) Text(request.reason, style = Dray.Font.subhead.copy(color = Dray.secondary))
                        request.url?.let { url ->
                            // The system browser: the phone has no session browser for the agent to drive.
                            Row(
                                Modifier.clip(RoundedCornerShape(6.dp)).clickable { runCatching { uri.openUri(url) } },
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                Icon(Icons.AutoMirrored.Filled.OpenInNew, null, Modifier.size(14.dp), tint = Dray.text)
                                Text(hostOf(url), Modifier.widthIn(max = 260.dp), style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (pasting) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (closest != null) Box(
                            // Its icon lines up with the card's text edge; no tooltip, as on the desktop.
                            Modifier.pullStart(10.dp).size(CONTROL).clip(CircleShape).clickable(enabled = !busy) { pasting = false }
                                .semantics { contentDescription = "Use saved" },
                            contentAlignment = Alignment.Center,
                        ) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null, Modifier.size(20.dp), tint = Dray.secondary) }
                        Box(
                            Modifier.weight(1f).height(CONTROL).clip(controlShape).background(fieldFill).padding(horizontal = 12.dp),
                            contentAlignment = Alignment.CenterStart,
                        ) {
                            if (value.isEmpty()) Text("Paste the value", style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 1)
                            BasicTextField(
                                value, { value = it; error = null },
                                Modifier.fillMaxWidth().semantics { contentDescription = title },
                                enabled = !busy,
                                singleLine = true,
                                textStyle = Dray.Font.subhead.copy(fontFamily = FontFamily.Monospace),
                                cursorBrush = SolidColor(Dray.text),
                                // A password keyboard learns nothing; no autofill hint, so no password manager offers to keep it.
                                visualTransformation = PasswordVisualTransformation(),
                                keyboardOptions = KeyboardOptions(
                                    capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                                    keyboardType = KeyboardType.Password, imeAction = ImeAction.Send,
                                ),
                                keyboardActions = KeyboardActions(onSend = { send(Answer.Paste) }),
                            )
                        }
                        // A passphrase goes out with it, so Share follows that field instead.
                        if (need == VaultNeed.None) share()
                    }
                } else {
                    // The title names what was asked for, so another name is said before it is shared.
                    if (locked && (pick != request.name || closest != request.name))
                        SavedPick(pick, many = saved.size > 1, enabled = !busy) { picking = true }
                    if (locked) PassphraseField(
                        passphrase, { passphrase = it; wrong = false; error = null }, "Passphrase", Modifier.fillMaxWidth(),
                        label = "Vault passphrase", wrong = wrong, enabled = !busy, done = { send(Answer.Saved) },
                    )
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (locked) FilledButton(
                            if (sending == Answer.Saved) "Unlocking…" else "Unlock and share",
                            enabled = !busy && passReady,
                            icon = { Icon(Icons.Filled.LockOpen, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
                        ) { send(Answer.Saved) }
                        else Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                            val split = saved.size > 1
                            FilledButton(
                                buildAnnotatedString {
                                    append("Use saved ")
                                    withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append(pick) }
                                },
                                enabled = !busy && passReady,
                                shape = if (split) RoundedCornerShape(topStart = Dray.Radius.md, bottomStart = Dray.Radius.md) else controlShape,
                                modifier = Modifier.widthIn(max = 240.dp),
                                icon = { Icon(Icons.Filled.Key, null, Modifier.size(16.dp), tint = Dray.onPrimary) },
                            ) { send(Answer.Saved) }
                            if (split) Box(
                                Modifier.size(CONTROL).clip(RoundedCornerShape(topEnd = Dray.Radius.md, bottomEnd = Dray.Radius.md))
                                    .background(Dray.primary).clickable(enabled = !busy) { picking = true }
                                    .semantics { contentDescription = "Pick another saved secret" },
                                contentAlignment = Alignment.Center,
                            ) { Icon(Icons.Filled.KeyboardArrowDown, null, Modifier.size(20.dp), tint = Dray.onPrimary) }
                        }
                        Text(
                            "Paste a new one",
                            Modifier.height(CONTROL).clip(controlShape).clickable(enabled = !busy) { pasting = true }
                                .padding(horizontal = 12.dp).wrapLine(),
                            style = Dray.Font.subhead.copy(color = Dray.secondary),
                        )
                    }
                }

                Column {
                    if (pasting) SwitchLine("Save to Vault", keeps, enabled = !busy && !auto) { keep = it }
                    SwitchLine("Let agents use it without asking you", auto, enabled = !busy) { auto = it }
                }

                when {
                    need == VaultNeed.New -> NewPassphrase(
                        passphrase, repeat, !busy, { p, r -> passphrase = p; repeat = r; error = null },
                        done = { send(if (pasting) Answer.Paste else Answer.Saved) },
                        after = if (pasting) ({ share() }) else null,
                    )
                    need == VaultNeed.Unlock && pasting -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PassphraseField(
                            passphrase, { passphrase = it; wrong = false; error = null }, "Vault passphrase", Modifier.weight(1f),
                            wrong = wrong, enabled = !busy, done = { send(Answer.Paste) },
                        )
                        share()
                    }
                }

                error?.let { Text(sentence(it), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
            }
        }
        if (pasting) Text(lifeLine(keeps, request.task), Modifier.padding(horizontal = 16.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))
    }
    if (picking) SecretPicker(saved, pick, request.name, store.name(key.server), { pick = it }) { picking = false }
}

/**
 * Several names one `dray secret request` asked at once, the desktop's `SecretGroupRequest`: a row
 * each on one tile, its field with Save to Vault and Auto as icon toggles, and a × that folds the row
 * to its struck name until Share. One Share answers them all in one call, so the agent gets one
 * prompt; the card's own × declines every row.
 */
@Composable
fun SecretGroupCard(key: SessionKey, asks: List<SecretRequest>, asker: SecretParty?, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val uri = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    // Keyed by request id, so a field taken back leaves and the rest keep what was typed.
    val fields = remember { mutableStateMapOf<String, SecretField>() }
    val focus = remember { mutableMapOf<String, FocusRequester>() }
    fun fieldOf(ask: SecretRequest) = fields[ask.requestId] ?: SecretField.fresh(ask)
    fun setField(ask: SecretRequest, change: (SecretField) -> SecretField) { fields[ask.requestId] = change(fieldOf(ask)) }
    var sending by remember { mutableStateOf<Answer?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var picking by remember { mutableStateOf<SecretRequest?>(null) }
    var passphrase by remember { mutableStateOf("") }
    var repeat by remember { mutableStateOf("") }
    var wrong by remember { mutableStateOf(false) }
    val busy = sending != null
    val first = asks.first()
    val all = asks.map(::fieldOf)
    val pasted = all.filter { !it.declined && it.pasting }
    val kept = pasted.count { it.keep || it.auto }
    val need = vaultNeed(asks.map { vaultNeed(store.vaults[key.server], it.task, fieldOf(it)) })
    val passReady = passphraseReady(need, passphrase, repeat)

    fun send(declineAll: Boolean) {
        if (busy) return
        if (!declineAll) {
            // Send on a field with another still empty goes on to that one.
            asks.firstOrNull { fieldOf(it).let { f -> !f.declined && f.pasting && !f.filled } }?.let {
                focus[it.requestId]?.requestFocus()
                return
            }
            if (!secretCardReady(all) || !passReady) return
        }
        sending = if (declineAll) Answer.Decline else Answer.Paste
        error = null
        val answers = asks.map { secretReply(it.requestId, fieldOf(it), declineAll) }
        scope.launch {
            try {
                store.answerSecrets(key, answers, passphrase.takeIf { !declineAll && need != VaultNeed.None })
                fields.clear()
                passphrase = ""
                repeat = ""
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            } catch (e: Exception) {
                if (!declineAll && need == VaultNeed.Unlock && wrongPassphrase(e.message)) wrong = true
                else error = e.message ?: "Couldn't answer"
                sending = null
            }
        }
    }

    val decline = @Composable { CloseTarget("Decline", enabled = !busy) { send(true) } }

    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Dray.Radius.group))
                .background(Dray.well)
                .border(1.dp, Dray.hairline, RoundedCornerShape(Dray.Radius.group))
                .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                asker?.let { party -> AskerRow(party, decline) }
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(verticalAlignment = Alignment.Top) {
                        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            KeyTile()
                            Text(
                                first.label ?: "${asks.size} secrets",
                                Modifier.padding(top = (KEY_TILE - 20.dp) / 2),
                                style = Dray.Font.subhead.copy(fontWeight = FontWeight.SemiBold),
                            )
                        }
                        if (asker == null) Box(Modifier.height(KEY_TILE), contentAlignment = Alignment.Center) { decline() }
                    }
                    ReasonLine(first.reason, first.url, uri)
                }
            }

            // One tile 4dp in from the card's edge, its rows split by the card's own fill.
            Column(
                Modifier.fillMaxWidth().layout { m, c ->
                    val out = 12.dp.roundToPx()
                    val p = m.measure(c.copy(minWidth = c.maxWidth + out * 2, maxWidth = c.maxWidth + out * 2))
                    layout(c.maxWidth, p.height) { p.place(-out, 0) }
                }.clip(RoundedCornerShape(TILE_RADIUS)).background(secretTileFill),
            ) {
                asks.forEachIndexed { i, ask ->
                    if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(Dray.well))
                    val field = fieldOf(ask)
                    GroupRow(
                        ask, field, busy,
                        focus = focus.getOrPut(ask.requestId) { FocusRequester() },
                        set = { change -> error = null; setField(ask, change) },
                        pick = { picking = ask },
                        send = { send(false) },
                    )
                }
            }

            when (need) {
                VaultNeed.New -> NewPassphrase(passphrase, repeat, !busy, { p, r -> passphrase = p; repeat = r; error = null }, done = { send(false) })
                VaultNeed.Unlock -> PassphraseField(
                    passphrase, { passphrase = it; wrong = false; error = null }, "Vault passphrase", Modifier.fillMaxWidth(),
                    wrong = wrong, enabled = !busy, done = { send(false) },
                )
                VaultNeed.None -> {}
            }

            // Full width on a phone, where the rows above fill the card; a tablet's wider card keeps it at its size.
            val phone = LocalConfiguration.current.smallestScreenWidthDp < 600
            FilledButton(
                if (sending == Answer.Paste) "Sharing…" else "Share",
                enabled = !busy && secretCardReady(all) && passReady,
                modifier = if (phone) Modifier.fillMaxWidth() else Modifier,
                icon = { Icon(Icons.Filled.VerifiedUser, null, Modifier.size(18.dp), tint = Dray.onPrimary) },
            ) { send(false) }

            error?.let { Text(sentence(it), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
        }
        if (pasted.isNotEmpty()) Text(
            lifeLine(if (kept == 0) false else kept == pasted.size, first.task, some = kept in 1 until pasted.size),
            Modifier.padding(horizontal = 16.dp),
            style = Dray.Font.footnote.copy(color = Dray.tertiary),
        )
    }
    picking?.let { ask ->
        SecretPicker(ask.savedNames, fieldOf(ask).pick, ask.name, store.name(key.server), { p -> setField(ask) { it.copy(pick = p) } }) { picking = null }
    }
}

/** Whether an answer's vault passphrase is there to go with it, where it needs one. */
private fun passphraseReady(need: VaultNeed, passphrase: String, repeat: String): Boolean = when (need) {
    VaultNeed.None -> true
    VaultNeed.New -> passphraseProblem(passphrase, repeat) == null
    VaultNeed.Unlock -> passphrase.isNotEmpty()
}

/** A grouped card's row: the name and its ×, then the field with its two toggles. Declined, the struck name and Undo. */
@Composable
private fun GroupRow(
    ask: SecretRequest,
    field: SecretField,
    busy: Boolean,
    focus: FocusRequester,
    set: ((SecretField) -> SecretField) -> Unit,
    pick: () -> Unit,
    send: () -> Unit,
) {
    Column(Modifier.fillMaxWidth().padding(start = 12.dp, end = 8.dp, top = 8.dp, bottom = if (field.declined) 8.dp else 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.heightIn(min = 32.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                ask.name,
                Modifier.weight(1f),
                style = Dray.Font.footnote.copy(
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Medium,
                    color = if (field.declined) Dray.tertiary else Dray.text,
                    textDecoration = if (field.declined) TextDecoration.LineThrough else null,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (field.declined) RowLink("Undo", enabled = !busy) { set { it.copy(declined = false) } }
            else {
                // On the name's line, as iOS has it, so the field keeps its whole width.
                if (ask.closest != null) RowLink(if (field.pasting) "Use saved" else "Paste a new one", enabled = !busy) {
                    set { it.copy(pasting = !it.pasting) }
                }
                // The pasted text goes with the field it was typed in.
                CloseTarget("Decline ${ask.name}", enabled = !busy, size = 32.dp) { set { it.copy(declined = true, value = "") } }
            }
        }
        if (!field.declined) Row(Modifier.padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.weight(1f)) {
                if (field.pasting) Box(
                    Modifier.fillMaxWidth().height(CONTROL).clip(controlShape).background(fieldFill).padding(horizontal = 12.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (field.value.isEmpty()) Text("Paste the value", style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 1)
                    BasicTextField(
                        field.value, { v -> set { it.copy(value = v) } },
                        Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = ask.name },
                        enabled = !busy,
                        singleLine = true,
                        textStyle = Dray.Font.subhead.copy(fontFamily = FontFamily.Monospace),
                        cursorBrush = SolidColor(Dray.text),
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Password, imeAction = ImeAction.Send,
                        ),
                        keyboardActions = KeyboardActions(onSend = { send() }),
                    )
                } else SavedPick(field.pick, many = ask.savedNames.size > 1, enabled = !busy, choose = pick)
            }
            // Use saved keeps nothing new, so it has no lock and its field takes that room.
            if (field.pasting) IconToggle(field.keep || field.auto, "Save to Vault", enabled = !busy && !field.auto, { set { it.copy(keep = !it.keep) } }) { tint ->
                Icon(Icons.Filled.Lock, null, Modifier.size(18.dp), tint = tint)
            }
            IconToggle(field.auto, "Let agents use it without asking you", enabled = !busy, { set { it.copy(auto = !it.auto) } }) { tint ->
                NewBotGlyph(tint, 18.dp)
            }
        }
    }
}

/**
 * Shaped like the field it stands in for: the saved one a card sends, with a ⌄ where there is another to
 * pick. A long name wraps: cut short, it could hide the `_PROD` that tells it from another.
 */
@Composable
private fun SavedPick(pick: String, many: Boolean, enabled: Boolean, choose: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = CONTROL).clip(controlShape).background(fieldFill)
            .clickable(enabled = enabled && many, onClick = choose).padding(horizontal = 12.dp, vertical = 8.dp)
            .semantics { contentDescription = if (many) "Use saved $pick, or pick another" else "Use saved $pick" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(Icons.Filled.Key, null, Modifier.size(16.dp), tint = Dray.text)
        Text(
            buildAnnotatedString {
                append("Use saved ")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append(pick) }
            },
            Modifier.weight(1f), style = Dray.Font.subhead,
        )
        if (many) Icon(Icons.Filled.KeyboardArrowDown, null, Modifier.size(18.dp), tint = Dray.secondary)
    }
}

/** A row's quiet text button on the name's line: Undo, or the switch between pasting and a saved one. */
@Composable
private fun RowLink(label: String, enabled: Boolean, onClick: () -> Unit) {
    Text(
        label,
        Modifier.height(32.dp).clip(RoundedCornerShape(Dray.Radius.sm)).clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 8.dp).wrapLine(),
        style = Dray.Font.footnote.copy(color = Dray.secondary),
        maxLines = 1,
    )
}

/** On, the add green on its own wash; off, an outlined square. Settings › Vault's toggle on the desktop. */
@Composable
private fun IconToggle(on: Boolean, label: String, enabled: Boolean, toggle: () -> Unit, icon: @Composable (Color) -> Unit) {
    val haptics = LocalHapticFeedback.current
    Box(
        Modifier.size(CONTROL).clip(controlShape)
            .then(if (on) Modifier.background(Dray.add.copy(alpha = 0.15f)) else Modifier.border(1.dp, Dray.border, controlShape))
            .toggleable(on, enabled = enabled, role = Role.Switch) { haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove); toggle() }
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { icon(if (on) Dray.add else Dray.secondary) }
}

/** The sidebar's New bot glyph, the desktop's `NewBotIcon`: a soft square with two eyes knocked out. */
@Composable
private fun NewBotGlyph(tint: Color, size: Dp) {
    Canvas(Modifier.size(size)) {
        val face = Path().apply { addRoundRect(RoundRect(1.75f, 2.25f, 14.25f, 13.75f, CornerRadius(5f))) }
        val eyes = Path().apply {
            addRoundRect(RoundRect(5.35f, 6f, 7.15f, 9.8f, CornerRadius(0.9f)))
            addRoundRect(RoundRect(8.85f, 6f, 10.65f, 9.8f, CornerRadius(0.9f)))
        }
        val glyph = Path().apply { op(face, eyes, PathOperation.Difference) }
        scale(this.size.width / 16f, pivot = Offset.Zero) { drawPath(glyph, tint) }
    }
}

/** A 36dp × that rides its line, as the single card's Decline does. */
@Composable
internal fun CloseTarget(label: String, enabled: Boolean, size: Dp = 36.dp, onClick: () -> Unit) {
    Box(
        Modifier.size(size).offset(x = 6.dp).clip(CircleShape).clickable(enabled = enabled, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Icon(Icons.Filled.Close, null, Modifier.size(18.dp), tint = Dray.secondary) }
}

@Composable
internal fun AskerRow(party: SecretParty, decline: @Composable () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        val open = LocalOpenSession.current
        Row(
            Modifier.weight(1f).clip(RoundedCornerShape(6.dp))
                .clickable(enabled = party.key != null && open != null) { party.key?.let { open?.invoke(it) } },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (party.bot != null) BotFace(party.bot, 18.dp) else BotFace(party.seed, size = 18.dp)
            Text(party.title, Modifier.weight(1f, fill = false), style = Dray.Font.subhead.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
            party.machine?.let { MachineMark(it) }
        }
        Box(Modifier.rideLine(20.dp)) { decline() }
    }
}

@Composable
private fun KeyTile() {
    Box(
        Modifier.size(KEY_TILE).clip(RoundedCornerShape(Dray.Radius.sm)).background(Dray.raised),
        contentAlignment = Alignment.Center,
    ) { Icon(Icons.Filled.Key, null, Modifier.size(16.dp), tint = Dray.text) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ReasonLine(reason: String, url: String?, uri: androidx.compose.ui.platform.UriHandler) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        if (reason.isNotBlank()) Text(reason, style = Dray.Font.subhead.copy(color = Dray.secondary))
        url?.let { u ->
            Row(
                Modifier.clip(RoundedCornerShape(6.dp)).clickable { runCatching { uri.openUri(u) } },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(Icons.AutoMirrored.Filled.OpenInNew, null, Modifier.size(14.dp), tint = Dray.text)
                Text(hostOf(u), Modifier.widthIn(max = 260.dp), style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/**
 * The card's ⌄: every secret saved on the answering machine, the current pick ticked. Picking one
 * makes it the card's Use saved; nothing is sent until that is tapped. A search sits on top once
 * there are more than [SECRET_SEARCH_AFTER].
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SecretPicker(names: List<String>, pick: String, asked: String, machine: String, choose: (String) -> Unit, close: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    val searchable = names.size > SECRET_SEARCH_AFTER
    var query by remember { mutableStateOf("") }
    val shown = matchSecrets(names, query)
    // Open full height where a search is, so the keyboard never sits over the list.
    ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = searchable), containerColor = Dray.card) {
        Column(Modifier.imePadding().padding(horizontal = Dray.Space.l), verticalArrangement = Arrangement.spacedBy(Dray.Space.m)) {
            Column(Modifier.padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Use a saved secret", style = Dray.Font.headline)
                Text(
                    buildAnnotatedString {
                        append("Saved on $machine. The agent gets it as ")
                        withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append(asked) }
                        append(".")
                    },
                    style = Dray.Font.footnote.copy(color = Dray.secondary),
                )
            }
            if (searchable) Row(
                Modifier.fillMaxWidth().height(CONTROL).clip(controlShape).background(Dray.raised).padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Icons.Outlined.Search, null, Modifier.size(18.dp), tint = Dray.tertiary)
                Box(Modifier.weight(1f)) {
                    if (query.isEmpty()) Text("Search secrets", style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 1)
                    BasicTextField(
                        query, { query = it }, Modifier.fillMaxWidth().semantics { contentDescription = "Search secrets" },
                        singleLine = true, textStyle = Dray.Font.subhead, cursorBrush = SolidColor(Dray.text),
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search,
                        ),
                        keyboardActions = KeyboardActions(onSearch = { shown.firstOrNull()?.let { choose(it); close() } }),
                    )
                }
            }
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Dray.Space.xxl)) {
                if (shown.isEmpty()) Text("No saved secret matches.", Modifier.padding(horizontal = 4.dp, vertical = 8.dp), style = Dray.Font.subhead.copy(color = Dray.tertiary))
                else PickCard {
                    shown.forEachIndexed { i, n ->
                        if (i > 0) PickDivider()
                        Row(
                            Modifier.clickable {
                                haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                choose(n)
                                close()
                            }.rowFrame(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Icon(Icons.Filled.Key, null, Modifier.size(16.dp), tint = Dray.tertiary)
                            Text(n, Modifier.weight(1f), style = Dray.Font.body.copy(fontFamily = FontFamily.Monospace), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (n == pick) Icon(Icons.Filled.Check, "Picked", Modifier.size(18.dp), tint = Dray.text)
                        }
                    }
                }
            }
        }
    }
}

/**
 * What happens to a pasted value, as the server does it: a file deleted after a day unless saved,
 * and a relayed task always gets that day-long copy on its own machine. "Out of chat and logs" and
 * no more: the agent can read the file, so it could still print it.
 */
private fun lifeLine(keeps: Boolean, task: SecretTask?, some: Boolean = false): String {
    val out = "Kept out of chat and logs."
    if (task != null) return "$out On ${task.machine} for 24 hours or until it restarts."
    if (some) return "$out Unsaved ones go in 24 hours or on a restart."
    return if (keeps) "$out Saved on this machine." else "$out Gone in 24 hours or on a restart."
}

/** The card's light button. Disabled, it keeps its strength and only stops answering. */
@Composable
internal fun FilledButton(
    label: Any,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    shape: RoundedCornerShape = controlShape,
    icon: @Composable () -> Unit,
    onClick: () -> Unit,
) {
    Row(
        modifier.height(CONTROL).clip(shape).background(Dray.primary).clickable(enabled = enabled, onClick = onClick).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        // Centred where a modifier stretches it, as the grouped card's Share does on a phone.
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
    ) {
        icon()
        val style = Dray.Font.pill.copy(color = Dray.onPrimary)
        when (label) {
            is androidx.compose.ui.text.AnnotatedString -> Text(label, style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
            else -> Text(label.toString(), style = style, maxLines = 1)
        }
    }
}

/** A switch with its words, the row the whole tap target. */
@Composable
private fun SwitchLine(label: String, on: Boolean, enabled: Boolean, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(RoundedCornerShape(Dray.Radius.sm)).clickable(enabled = enabled) { set(!on) },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(label, Modifier.weight(1f), style = Dray.Font.subhead.copy(color = Dray.secondary))
        PickSwitch(on, enabled = enabled, set = set)
    }
}

/** The server glyph and name for a task on another machine than the chat's. */
@Composable
private fun MachineMark(machine: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        Icon(Icons.Outlined.Dns, null, Modifier.size(12.dp), tint = Dray.tertiary)
        Text(machine, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1)
    }
}

/** Measures whole but takes `line` of height, centred on it, so a larger target rides a text line. */
internal fun Modifier.rideLine(line: Dp) = layout { measurable, constraints ->
    val p = measurable.measure(constraints.copy(minHeight = 0, maxHeight = androidx.compose.ui.unit.Constraints.Infinity))
    val h = line.roundToPx()
    layout(p.width, h) { p.place(0, (h - p.height) / 2) }
}

/** Draws `by` further toward the start and gives that room back, so what follows sits closer too. */
private fun Modifier.pullStart(by: Dp) = layout { measurable, constraints ->
    val p = measurable.measure(constraints)
    val pull = by.roundToPx()
    layout(p.width - pull, p.height) { p.placeRelative(-pull, 0) }
}

/** Centres a single-line text vertically inside a fixed height. */
private fun Modifier.wrapLine() = layout { measurable, constraints ->
    val p = measurable.measure(constraints.copy(minHeight = 0))
    val h = if (constraints.hasBoundedHeight) constraints.maxHeight else p.height
    layout(p.width, h) { p.place(0, (h - p.height) / 2) }
}

private fun hostOf(url: String): String = runCatching {
    val u = java.net.URI(url)
    val host = u.host ?: return@runCatching url
    host + (u.rawPath?.takeIf { it.isNotEmpty() && it != "/" } ?: "")
}.getOrDefault(url)

// Lines

/**
 * The task a relayed card answers, where the phone can reach it: the chat's server, or the shared
 * machine it runs on (MergeCardView's rule).
 */
fun Store.secretTaskKey(server: String, task: SecretTask): SessionKey? {
    val here = SessionKey(server, task.sessionId)
    if (items[here] != null) return here
    return servers.firstOrNull { it.via?.parent == server && (it.via.machine == task.machine || it.name == task.machine) }
        ?.let { SessionKey(it.id, task.sessionId) }
}

/** A relayed card's asker: the task on another machine. */
fun Store.secretTaskParty(server: String, task: SecretTask): SecretParty {
    val key = secretTaskKey(server, task)
    val title = key?.let { items[it]?.title }?.ifEmpty { null } ?: task.title.ifEmpty { "Task" }
    return SecretParty(task.sessionId, null, title, task.machine.ifEmpty { null }, key)
}

/** A hidden task's own card drawn in its bot's chat: the task, on the chat's machine. */
fun Store.secretSessionParty(key: SessionKey): SecretParty =
    SecretParty(key.id, null, items[key]?.title?.ifEmpty { null } ?: "Task", null, key)

/** The bot a task reports to, at any depth, on the task's own server. */
private fun Store.botAbove(key: SessionKey): SecretParty? {
    var at = items[key]?.parentSessionId
    repeat(8) {
        val id = at ?: return null
        val k = SessionKey(key.server, id)
        bot(k)?.let { return SecretParty(it.id, it, it.name, null, k) }
        at = items[k]?.parentSessionId?.takeIf { it != id }
    }
    return null
}

/** A secret line in a task's chat: a closed card, or an ask its bot's chat answers. */
@Composable
fun SecretItemLine(item: Item.Secret) {
    val store = LocalStore.current
    val key = LocalCallSession.current
    val answer = item.answer
    if (answer != null) {
        SecretAnswerLine(answer, key?.server)
        return
    }
    val name = item.askedName ?: return
    val bot = key?.let { store.botAbove(it) }
    SecretLine(signIn = item.askedSignIn != null) {
        Text("Asked", style = lineStyle)
        if (bot != null) PartyChip(bot) else Text("its bot", style = lineStyle)
        if (item.askedSignIn != null) Text("to sign in to ${item.askedSignIn}", style = lineStyle)
        else Text(nameWords("for ", name), style = lineStyle)
    }
}

/**
 * "Saved NAME for 24 hours", "Used saved NAME", "Declined NAME", "Sent NAME to <task>": never the
 * value or where it went. A sign-in card's line reads by its service: "Signed in to GitHub", "Sent
 * the Claude sign-in code", "Declined to sign in to Vercel".
 */
@Composable
fun SecretAnswerLine(answer: SecretAnswer, server: String?) {
    val store = LocalStore.current
    val party = answer.task?.let { t -> server?.let { store.secretTaskParty(it, t) } }
    val service = answer.signIn
    if (service != null) return SecretLine(signIn = true) {
        val said = when (answer.outcome) {
            "declined" -> "Declined to sign in to $service" + if (party != null) " for" else ""
            "signed_in" -> "Signed in to $service" + if (party != null) " for" else ""
            else -> "Sent the $service sign-in code" + if (party != null) " to" else ""
        }
        Text(said, style = lineStyle)
        party?.let { PartyChip(it) }
    }
    SecretLine {
        val said = when {
            answer.outcome == "declined" -> nameWords("Declined ", answer.name, if (party != null) " for" else "")
            party != null -> nameWords("Sent ", answer.name, " to")
            answer.outcome == "used" -> nameWords("Used saved ", answer.name, if (answer.auto) " without asking" else "")
            else -> nameWords("Saved ", answer.name, if (answer.kept) " on this machine" else " for 24 hours")
        }
        Text(said, style = lineStyle)
        party?.let { PartyChip(it) }
    }
}

private val lineStyle get() = Dray.Font.subhead.copy(color = Dray.tertiary)

private fun nameWords(before: String, name: String, after: String = "") = buildAnnotatedString {
    append(before)
    withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append(name) }
    append(after)
}

/** Opens on the card's own key, or a sign-in card's own glyph, in the line's muted colour. */
@Composable
private fun SecretLine(signIn: Boolean = false, content: @Composable RowScope.() -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Icon(if (signIn) Icons.AutoMirrored.Filled.Login else Icons.Filled.Key, null, Modifier.size(15.dp), tint = Dray.tertiary)
        content()
    }
}

/** Shrinks to its line rather than push the line's words off it. */
@Composable
private fun RowScope.PartyChip(party: SecretParty) {
    val open = LocalOpenSession.current
    Box(Modifier.weight(1f, fill = false)) {
        Chip(party.seed, party.bot, party.title, party.key?.takeIf { open != null }?.let { k -> { open!!(k) } })
    }
}
