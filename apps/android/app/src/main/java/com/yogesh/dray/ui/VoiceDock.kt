package com.yogesh.dray.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.graphics.graphicsLayer
import kotlin.math.roundToInt
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.yogesh.dray.model.Model
import com.yogesh.dray.model.Picks
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.voice.Dictation
import com.yogesh.dray.voice.Dictations
import com.yogesh.dray.voice.dictationEngine
import com.yogesh.dray.voice.typesOnly
import com.yogesh.dray.wire.jsonOf
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.UUID

/** Where the dock is: resting under the list, or open over it. */
private enum class DockPhase { Rest, Recording, Transcribing, Ready }

/** The new task's words, kept in `store.drafts` like any reply's. */
val NewTaskDraft = SessionKey("", "new-task")

/**
 * The bottom of the list: the voice orb, tapped to talk, and the picks a new task starts on. A tap
 * opens the dock over the list — recording until tapped again or Done, then transcribing, then the
 * words ready to start or to add to with another tap. The keyboard edits the same text in a sheet,
 * and a swipe up opens it too. VoiceDock.swift. Everything about the task itself — its picks,
 * starting it, saving it as a draft — comes from the caller.
 */
@Composable
fun VoiceDock(
    sending: Boolean,
    /** The task can start: words, a machine and a project. */
    ready: Boolean,
    /** Why the last start failed, said where dictation's notes are. */
    failure: String?,
    clearFailure: () -> Unit,
    start: () -> Unit,
    picks: @Composable (DockTools) -> Unit,
    /** Where attached files go as they are picked; null while that is not known. */
    uploadTo: String?,
    modifier: Modifier = Modifier,
    saveDraft: (() -> Unit)? = null,
    /** Whose words: the new task's, or a session's reply. */
    draft: SessionKey = NewTaskDraft,
    words: DockWords = DockWords.Task,
    /**
     * Open, the list's dock covers the list. A session's dock stays at its foot instead, the words
     * waiting as the bubble they will send as, since the transcript above is what they answer.
     */
    covers: Boolean = true,
    /** Lines over the orb: a reply's agent switch, for one. */
    header: (@Composable () -> Unit)? = null,
    /** The words were discarded, not sent: what they came from lets go of them. */
    discarded: () -> Unit = {},
    /** Where the field's `/` and `@` pickers read from; none on a dock with no folder yet. */
    menu: MenuSource? = null,
    /** The agent's guess at the next message, drawn while there are no words: a tap takes it. */
    suggestion: String? = null,
    /** The keyboard changed the words, unlike dictation or a draft filling them in. */
    typed: () -> Unit = {},
    /** How long a pick of `uploadTo` stands before files go there. */
    uploadWait: Long = 0,
) {
    val store = LocalStore.current
    val haptics = LocalHapticFeedback.current
    val dictation = Dictations.state(draft)
    val text = store.drafts[draft].orEmpty()
    val hasText = text.isNotBlank()
    val files = store.trays[draft]
    val attach = rememberAttach(draft)
    KeepUploading(draft, uploadTo, uploadWait)
    val ghost = suggestion?.takeIf { text.isEmpty() }
    val change = { s: String -> store.drafts[draft] = s; typed() }
    // The phone's Tab: the words become the draft, ready to send or edit.
    val accept = { g: String ->
        store.drafts[draft] = g
        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
    }
    // Never mid-recording, or losing the one server that could would take Done away with the mic still on.
    val typing = store.typesOnly && dictation == Dictation.Idle
    val phase = when {
        typing -> DockPhase.Rest
        dictation == Dictation.Starting || dictation == Dictation.Recording -> DockPhase.Recording
        dictation == Dictation.Transcribing -> DockPhase.Transcribing
        hasText || files.isNotEmpty() -> DockPhase.Ready
        else -> DockPhase.Rest
    }
    val open = phase != DockPhase.Rest
    val busy = phase == DockPhase.Recording || phase == DockPhase.Transcribing
    var hint by remember { mutableStateOf<String?>(null) }
    var confirming by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var sheetTitle by remember { mutableStateOf(words.blank) }
    val withMic = rememberWithMic(draft)
    val note = Dictations.notes[draft] ?: failure
    LaunchedEffect(phase) { confirming = false }
    LaunchedEffect(hint) { if (hint != null) { delay(2000); hint = null } }

    fun edit() {
        sheetTitle = if (hasText) words.edit else words.blank
        if (Dictations.kept[draft] == null) Dictations.notes.remove(draft)
        clearFailure()
        editing = true
    }

    // Tap to talk, tap again to stop: the orb is never held.
    fun tapped() {
        if (dictation == Dictation.Recording) return Dictations.stop(store, draft)
        if (busy) return
        val engine = store.dictationEngine() ?: run { hint = "Nothing can transcribe right now. Type instead."; return }
        // A kept recording is the only copy of what was said; it goes by Retry or Discard, never by a new tap.
        if (Dictations.kept[draft] != null) return
        Dictations.dismiss(draft)
        clearFailure()
        withMic {
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            Dictations.start(store, engine, draft)
        }
    }

    // The page showing through at rest, and nearly closed over the list once open.
    val backdrop = when {
        !covers -> Brush.verticalGradient(0f to Dray.page.copy(alpha = 0f), 0.22f to Dray.page)
        phase == DockPhase.Rest -> Brush.verticalGradient(0f to Dray.page.copy(alpha = 0f), 0.26f to Dray.page)
        phase == DockPhase.Ready -> Brush.verticalGradient(listOf(Dray.page.copy(alpha = 0.97f), Dray.page))
        else -> Brush.verticalGradient(0f to Dray.page.copy(alpha = 0.6f), 0.45f to Dray.page.copy(alpha = 0.88f), 0.7f to Dray.page)
    }

    Column(
        modifier
            .fillMaxWidth()
            .then(if (open && covers) Modifier.fillMaxSize() else Modifier)
            .background(backdrop)
            // Open, the dock is the screen: a touch on it never reaches the list behind.
            .then(if (open && covers) Modifier.clickable(remember { androidx.compose.foundation.interaction.MutableInteractionSource() }, null) {} else Modifier)
            .navigationBarsPadding()
            .padding(horizontal = 20.dp)
            .padding(top = if (open && covers) 0.dp else if (covers) 44.dp else 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Bottom,
    ) {
        header?.invoke()
        if (phase == DockPhase.Ready) {
            if (covers) SpokenText(text, Modifier.weight(1f), low = files.isNotEmpty()) { edit() }
            Tray(draft, uploadTo, Modifier.padding(top = if (covers) 10.dp else 0.dp, bottom = 14.dp))
            if (!covers && hasText) WaitingBubble(text) { edit() }
        } else if (open && covers) {
            Spacer(Modifier.weight(1f))
        }
        if (!open) {
            val line = hint ?: note
            if (line != null) KeptNote(line, draft, Modifier.padding(bottom = 14.dp))
            else if (ghost != null && !typing) GhostLine(ghost, Modifier.padding(bottom = 12.dp)) { accept(ghost) }
            else if (!typing) Text("Swipe up to type", Modifier.padding(bottom = 14.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))
        }
        Column(
            Modifier.fillMaxWidth().padding(bottom = 24.dp).pointerSwipeUp(phase == DockPhase.Rest && !typing) { edit() },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (typing) {
                ChatField(words.field, text, change, sending, sendable = ready && !sending, send = start, menu = menu, attach = attach, ghost = ghost, tray = if (files.isEmpty()) null else ({
                    Tray(draft, uploadTo, Modifier.padding(top = 10.dp), Dray.raised, 10.dp, 10.dp)
                })) { ghost?.let(accept) }
            } else {
                DockOrb(draft, if (open && phase != DockPhase.Ready) 120.dp else 76.dp, ::tapped)
            }
            AnimatedVisibility(open, enter = fadeIn(), exit = fadeOut()) {
                DockActions(
                    draft, phase, confirming, note, sending, ready,
                    onConfirm = { confirming = it },
                    onStart = start,
                    onDiscard = {
                        if (phase == DockPhase.Ready) { store.drafts.remove(draft); store.trays.clear(draft); clearFailure(); discarded() } else Dictations.cancel(draft)
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    },
                    saveDraft = saveDraft?.takeIf { hasText },
                    discardAsks = phase != DockPhase.Ready || hasText || files.isNotEmpty(),
                    words = words,
                    modifier = Modifier.padding(top = 24.dp),
                )
            }
            Box(Modifier.padding(top = if (open) 18.dp else 14.dp)) {
                picks(DockTools(if (busy) null else ({ AttachButton(attach) }), if (typing || busy) null else ({ KeyboardIcon(::edit) }), start = typing))
            }
        }
    }
    if (editing) TextSheet(sheetTitle, text, change, attach, { Tray(draft, uploadTo, fill = Dray.raised, bleedStart = 0.dp, bleedEnd = 31.dp) }, menu, ghost) { editing = false }
}

/** What the open dock's buttons say: Cancel and Done while recording, Cancel and Start once words are in, and the discard question. */
@Composable
private fun DockActions(
    draft: SessionKey, phase: DockPhase, confirming: Boolean, note: String?, sending: Boolean, ready: Boolean,
    onConfirm: (Boolean) -> Unit, onStart: () -> Unit, onDiscard: () -> Unit, saveDraft: (() -> Unit)?,
    discardAsks: Boolean, words: DockWords, modifier: Modifier = Modifier,
) {
    val store = LocalStore.current
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (confirming) {
            Text(if (phase == DockPhase.Ready) words.discard else "Discard this recording?", style = Dray.Font.subhead.copy(color = Dray.secondary))
        } else if (note != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(note, Modifier.weight(1f, fill = false), style = Dray.Font.subhead.copy(color = Dray.secondary), textAlign = TextAlign.Center)
                if (Dictations.kept[draft] != null) {
                    Text("Retry", Modifier.clickable { Dictations.retry(store, draft) }, style = Dray.Font.subhead)
                    Text("Discard", Modifier.clickable { Dictations.dismiss(draft) }, style = Dray.Font.subhead.copy(color = Dray.destructive))
                }
            }
        } else if (phase == DockPhase.Ready && Dictations.heard[draft] != null) {
            // The last recording is kept until these words are sent or discarded.
            Text("Transcribe again", Modifier.clickable { Dictations.again(store, draft) }, style = Dray.Font.subhead.copy(color = Dray.secondary))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (confirming) {
                if (phase == DockPhase.Ready && saveDraft != null) DockButton("Save draft", enabled = !sending) { saveDraft() }
                DockButton(if (phase == DockPhase.Recording) "Keep recording" else "Keep") { onConfirm(false) }
                DockButton("Discard", DockKind.Destructive) { onDiscard(); onConfirm(false) }
            } else {
                // Nothing said and nothing written: there is nothing to lose, so nothing to ask.
                DockButton("Cancel") { if (discardAsks) onConfirm(true) else onDiscard() }
                if (phase == DockPhase.Recording) {
                    DockButton("Done", DockKind.Primary, enabled = Dictations.state(draft) == Dictation.Recording, leading = {
                        Box(Modifier.size(12.dp).clip(RoundedCornerShape(3.dp)).background(Dray.onPrimary))
                    }, trailing = { StopTimer(Dictations.since[draft]) }) { Dictations.stop(store, draft) }
                } else {
                    DockButton(if (sending) "" else words.start, DockKind.Primary, enabled = phase == DockPhase.Ready && ready && !sending,
                        leading = if (sending) ({ CircularProgressIndicator(Modifier.size(16.dp), color = Dray.onPrimary, strokeWidth = 2.dp) }) else null,
                        onClick = onStart)
                }
            }
        }
    }
}

internal enum class DockKind { Plain, Primary, Destructive }

/** The open dock's pill buttons: a plain fill, the primary white, or red for Discard. */
@Composable
internal fun DockButton(
    label: String, kind: DockKind = DockKind.Plain, enabled: Boolean = true,
    leading: (@Composable () -> Unit)? = null, trailing: (@Composable () -> Unit)? = null, onClick: () -> Unit,
) {
    val fill = when (kind) {
        DockKind.Primary -> Dray.primary
        DockKind.Destructive -> Dray.destructive.copy(alpha = 0.18f)
        DockKind.Plain -> Dray.raised
    }
    val ink = when (kind) {
        DockKind.Primary -> Dray.onPrimary
        DockKind.Destructive -> Dray.destructive
        DockKind.Plain -> Dray.text
    }
    Row(
        // A layer that stays: `alpha` drops its own at 1, and the fill beside it was then left undrawn.
        Modifier.graphicsLayer { alpha = if (enabled) 1f else 0.4f }.height(48.dp).clip(RoundedCornerShape(24.dp)).background(fill)
            .clickable(enabled = enabled, onClick = onClick).padding(horizontal = 22.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        leading?.invoke()
        if (label.isNotEmpty()) Text(label, style = Dray.Font.pill.copy(color = ink))
        trailing?.invoke()
    }
}

/** How long the microphone has been open, m:ss. */
@Composable
internal fun StopTimer(since: Long?) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(since) { while (since != null) { now = System.currentTimeMillis(); delay(1000) } }
    val s = since?.let { ((now - it) / 1000).coerceAtLeast(0) } ?: 0
    Text("%d:%02d".format(s / 60, s % 60), Modifier.alpha(if (since == null) 0.4f else 1f),
        style = Dray.Font.footnoteStrong.copy(color = Dray.onPrimary.copy(alpha = 0.6f), fontFeatureSettings = "tnum"))
}

/** The words so far, large and dim at the top of the open dock, the newest in view, a tap away from editing. `low` rests them on what is attached. */
@Composable
private fun SpokenText(text: String, modifier: Modifier, low: Boolean, edit: () -> Unit) {
    val scroll = rememberScrollState()
    LaunchedEffect(text) { scroll.scrollTo(scroll.maxValue) }
    Box(modifier.fillMaxWidth(), contentAlignment = if (low) Alignment.BottomStart else Alignment.TopStart) {
        Text(
            text,
            Modifier.fillMaxWidth().verticalScroll(scroll).padding(top = 140.dp, bottom = if (low) 4.dp else 24.dp).clickable(onClickLabel = "Edit", onClick = edit),
            style = Dray.Font.title.copy(fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Normal, color = Dray.text.copy(alpha = 0.7f)),
        )
        Box(Modifier.align(Alignment.TopStart).fillMaxWidth().height(180.dp).background(Brush.verticalGradient(listOf(Dray.page, Color.Transparent))))
    }
}

/** What dictation said instead of words, under the resting orb; Retry and Discard beside it while the audio is kept. */
@Composable
internal fun KeptNote(line: String, draft: SessionKey, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(line, Modifier.weight(1f, fill = false), style = Dray.Font.footnote.copy(color = Dray.tertiary), textAlign = TextAlign.Center)
        if (Dictations.kept[draft] != null) {
            Text("Retry", Modifier.clickable { Dictations.retry(store, draft) }, style = Dray.Font.footnoteStrong)
            Text("Discard", Modifier.clickable { Dictations.dismiss(draft) }, style = Dray.Font.footnoteStrong.copy(color = Dray.destructive))
        }
    }
}

/** The orb's place where nothing can transcribe: a field growing to five lines, with its send beside it. */
@Composable
private fun ChatField(
    placeholder: String, text: String, change: (String) -> Unit, sending: Boolean, sendable: Boolean, send: () -> Unit, menu: MenuSource?, attach: Attach, tray: (@Composable () -> Unit)?,
    ghost: String? = null, accept: () -> Unit = {},
) {
    val words = rememberWords(text, change)
    // Over the keyboard only for its own words: a card's keyboard would lift it onto the card.
    var typing by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().onFocusChanged { typing = it.hasFocus }.then(if (typing) Modifier.imePadding() else Modifier)) {
        ComposerMenu(menu, words.value, pick = words::take)
        val shape = RoundedCornerShape(Dray.Radius.xl)
        Column(Modifier.fillMaxWidth().clip(shape).background(Dray.card).border(1.dp, Dray.border, shape)) {
            tray?.invoke()
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom) {
                val take = if (text.isEmpty() && ghost != null) accept else null
                val (swipe, follow) = rememberDraftSwipe(take)
                Box(Modifier.weight(1f).heightIn(min = 44.dp).then(swipe).padding(start = 16.dp, top = 11.dp, bottom = 11.dp)) {
                    if (take != null) GhostText(ghost!!, follow, maxLines = 5)
                    else if (text.isEmpty()) Text(placeholder, style = Dray.Font.body.copy(color = Dray.tertiary))
                    WordsField(words, attach, Modifier.fillMaxWidth().heightIn(max = 120.dp))
                    if (take != null) SparkleHit(follow, take)
                }
                Box(
                    Modifier.padding(6.dp).graphicsLayer { alpha = if (sendable) 1f else 0.3f }.size(32.dp).clip(RoundedCornerShape(16.dp)).background(Dray.text)
                        .clickable(enabled = sendable, onClickLabel = "Send", onClick = send),
                    contentAlignment = Alignment.Center,
                ) {
                    if (sending) CircularProgressIndicator(Modifier.size(14.dp), color = Dray.page, strokeWidth = 2.dp)
                    else Icon(Icons.Filled.ArrowUpward, null, Modifier.size(18.dp), tint = Dray.page)
                }
            }
        }
    }
}

/** The keyboard's way into the same text: a sheet holding it whole, what is attached beside the plus under it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TextSheet(
    title: String, text: String, change: (String) -> Unit, attach: Attach, tray: @Composable () -> Unit,
    menu: MenuSource? = null, ghost: String? = null, dismiss: () -> Unit,
) {
    val focus = remember { FocusRequester() }
    val words = rememberWords(text, change)
    ModalBottomSheet(dismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Dray.card) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 12.dp).imePadding(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, Modifier.weight(1f), style = Dray.Font.headline)
                Text("Done", Modifier.clickable(onClick = dismiss).padding(8.dp), style = Dray.Font.pill)
            }
            ComposerMenu(menu, words.value, Dray.raised, pick = words::take)
            val take = ghost?.takeIf { text.isEmpty() }?.let { g -> { change(g) } }
            val (swipe, follow) = rememberDraftSwipe(take)
            Box(Modifier.fillMaxWidth().heightIn(min = 132.dp, max = 360.dp).then(swipe)) {
                if (take != null) GhostText(ghost!!, follow)
                else if (text.isEmpty()) Text("What should it do?", style = Dray.Font.body.copy(color = Dray.tertiary))
                WordsField(words, attach, Modifier.fillMaxWidth().focusRequester(focus))
                if (take != null) SparkleHit(follow, take)
            }
            // The plus's 44dp hangs over the sheet's edge, so its icon sits in line with the words.
            Row(Modifier.offset(x = (-11).dp).height(56.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                AttachButton(attach, room = 44.dp)
                Box(Modifier.weight(1f)) { tray() }
            }
        }
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
}

/**
 * The agent's suggested next message over the resting orb, the desktop composer's ghost text, led
 * by a sparkle. A tap or a swipe right takes it in, as Tab does there.
 */
@Composable
private fun GhostLine(text: String, modifier: Modifier = Modifier, accept: () -> Unit) {
    val (swipe, follow) = rememberDraftSwipe(accept)
    Row(
        modifier.then(swipe).then(follow).clip(RoundedCornerShape(Dray.Radius.sm))
            .clickable(onClickLabel = "Use suggestion", onClick = accept).padding(4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Sparkle()
        Text(text, Modifier.weight(1f, fill = false), style = Dray.Font.subhead.copy(color = Dray.tertiary), maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

/** The ghost as a field's placeholder: the sparkle on its first line, then the words, following a swipe. */
@Composable
private fun GhostText(text: String, follow: Modifier, maxLines: Int = Int.MAX_VALUE) {
    Row(follow, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val line = with(LocalDensity.current) { Dray.Font.body.lineHeight.toDp() }
        Box(Modifier.height(line), contentAlignment = Alignment.Center) { Sparkle() }
        Text(text, style = Dray.Font.body.copy(color = Dray.tertiary), maxLines = maxLines, overflow = TextOverflow.Ellipsis)
    }
}

/** A tap on the sparkle takes the ghost, as the line over the orb does; one on the words still starts typing. Over the field, so the tap reaches it. */
@Composable
private fun SparkleHit(follow: Modifier, accept: () -> Unit) {
    Box(follow.size(SPARKLE_HIT).clip(RoundedCornerShape(Dray.Radius.sm)).clickable(onClickLabel = "Use suggestion", onClick = accept))
}

/** What marks a line as the agent's suggestion, not the reader's words. */
@Composable
private fun Sparkle() = Icon(Icons.Filled.AutoAwesome, null, Modifier.size(16.dp), tint = Dray.secondary)

/** The sparkle's tap target in a field. */
private val SPARKLE_HIT = 24.dp

/**
 * A left-to-right swipe takes the ghost in, Replies.kt's swipe to reply: the words follow the
 * finger, a light tick marks [SWIPE_REPLY], and letting go past it drafts them. Only a horizontal
 * drag is taken. Hands back the modifier that listens and the one that moves the words; both are
 * plain where `accept` is null.
 */
@Composable
private fun rememberDraftSwipe(accept: (() -> Unit)?): Pair<Modifier, Modifier> {
    val haptic = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val shift = remember { Animatable(0f) }
    val take by rememberUpdatedState(accept)
    val reach = with(LocalDensity.current) { SWIPE_REPLY.toPx() }
    var armed by remember { mutableStateOf(false) }
    if (accept == null) return Modifier to Modifier
    fun settle() = scope.launch { shift.animateTo(0f, spring(stiffness = Spring.StiffnessMediumLow)) }
    val listen = Modifier.pointerInput(Unit) {
        detectHorizontalDragGestures(
            onDragEnd = {
                if (armed) take?.invoke()
                armed = false
                settle()
            },
            onDragCancel = { armed = false; settle() },
        ) { change, dx ->
            change.consume()
            val next = (shift.value + dx).coerceIn(0f, reach)
            scope.launch { shift.snapTo(next) }
            val past = next >= reach
            if (past && !armed) haptic.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
            armed = past
        }
    }
    // Fading a little as it goes, as iOS's does, so the threshold reads as letting the words go.
    return listen to Modifier.offset { IntOffset(shift.value.roundToInt(), 0) }.graphicsLayer { alpha = 1f - 0.4f * (shift.value / reach) }
}

/** A swipe up over the resting dock opens the keyboard, as on iOS. */
private fun Modifier.pointerSwipeUp(on: Boolean, action: () -> Unit): Modifier = if (!on) this else pointerInput(Unit) {
    var dragged = 0f
    detectVerticalDragGestures(onDragStart = { dragged = 0f }, onDragEnd = { if (dragged < -60f) action() }) { _, dy -> dragged += dy }
}

/**
 * Runs what it is handed with the microphone allowed, asking Android first where it hasn't been.
 * A refusal is said in the draft's note, where a failed dictation would say it.
 */
@Composable
internal fun rememberWithMic(draft: SessionKey): (() -> Unit) -> Unit {
    val context = LocalContext.current
    var waiting by remember { mutableStateOf<(() -> Unit)?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val then = waiting
        waiting = null
        if (granted) then?.invoke()
        else Dictations.notes[draft] = "Dray can't use the microphone. Allow it in Android's settings, under Apps, Dray, Permissions."
    }
    return { then ->
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) then()
        else {
            waiting = then
            ask.launch(Manifest.permission.RECORD_AUDIO)
        }
    }
}


/** What a dock calls its words, iOS's titles for each dock. */
enum class DockWords(val field: String, val blank: String, val edit: String, val start: String, val discard: String) {
    Task("New task", "New task", "Edit task", "Start task", "Discard this task?"),
    Reply("Message", "Reply", "Edit message", "Send", "Discard this reply?"),
}

/** A reply's words, waiting to send as the bubble they will be: the last of them, a tap from editing. */
@Composable
private fun WaitingBubble(text: String, edit: () -> Unit) {
    Box(Modifier.fillMaxWidth().padding(bottom = 4.dp), contentAlignment = Alignment.CenterEnd) {
        Text(
            spokenTail(text),
            Modifier
                .widthIn(max = 290.dp)
                .clip(RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp, bottomStart = 20.dp, bottomEnd = 6.dp))
                .background(Dray.sent)
                .clickable(onClickLabel = "Edit", onClick = edit)
                .padding(horizontal = 14.dp, vertical = 10.dp),
            style = Dray.Font.body.copy(color = Dray.onSent),
            maxLines = 3,
        )
    }
}

/** The last hundred characters, cut at a word: what the bubble shows of a long reply. ReplyDock.swift's `spokenTail`. */
fun spokenTail(text: String, limit: Int = 100): String {
    val t = text.trim()
    if (t.length <= limit) return t
    val cut = t.takeLast(limit)
    val space = cut.indexOf(' ')
    return "…" + if (space in 0 until cut.length - 1) cut.substring(space + 1) else cut
}
