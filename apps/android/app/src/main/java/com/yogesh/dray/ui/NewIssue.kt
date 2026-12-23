package com.yogesh.dray.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.UnfoldMore
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.Issue
import com.yogesh.dray.model.IssueDraft
import com.yogesh.dray.model.IssueFilters
import com.yogesh.dray.model.IssueUnavailable
import com.yogesh.dray.model.TrackerLabel
import com.yogesh.dray.model.placesOf
import com.yogesh.dray.model.priorities
import com.yogesh.dray.model.priorityLabels
import com.yogesh.dray.model.trackerColor
import com.yogesh.dray.model.trackerPage
import com.yogesh.dray.wire.decodeOrNull
import com.yogesh.dray.wire.jsonOf
import kotlinx.coroutines.CancellationException

/** What a place's filters were read for, so another's labels and types never draw as its own. */
private data class PlaceFilters(val tracker: String, val place: String?, val filters: IssueFilters)

/** Files an issue on any tracker that takes one: `NewIssueDialog.tsx`. What is written stays when the page is left. */
@Composable
fun NewIssueScreen(server: String, place: String?, back: () -> Unit, created: (Issue) -> Unit) {
    val store = LocalStore.current
    val model = store.issues
    val view = model.integrations[server]
    val rows = view?.onIssues.orEmpty().filter { it.account != null && view!!.creates(it.id) }
    if (view == null || rows.isEmpty()) return LaunchedEffect(Unit) { back() }

    // [place] is what the Issues page is narrowed to, where a new one most likely goes; then where the last one went.
    val page = view.onPage(model.picks.tracker)?.id
    fun blank(tracker: String) = IssueDraft(tracker, place = place.takeIf { tracker == page } ?: model.picks.place(tracker))
    val draft = model.draft?.takeIf { d -> rows.any { it.id == d.tracker } }
        ?: remember { blank((rows.firstOrNull { it.id == page } ?: rows.first()).id) }
    fun set(next: IssueDraft) {
        model.draft = next
        model.refusal = null
    }
    LaunchedEffect(model.made) {
        val made = model.made ?: return@LaunchedEffect
        model.made = null
        created(made)
    }

    val uri = LocalUriHandler.current
    val busy = model.filing
    var unread by remember { mutableStateOf<String?>(null) }
    var read by remember { mutableStateOf<PlaceFilters?>(null) }

    // A Linear team brings no labels or types of its own.
    val asked = draft.place.takeIf { draft.tracker != "linear" }
    val name = view.name(draft.tracker)
    LaunchedEffect(draft.tracker, asked) {
        unread = null
        suspend fun ask(place: String?) {
            val got = decodeOrNull<IssueFilters>(store.call(server, "list_issue_filters", jsonOf("tracker" to draft.tracker, "repo" to place)))
                ?: throw IllegalStateException("The server's answer could not be read.")
            read = PlaceFilters(draft.tracker, place, got)
        }
        try {
            try {
                ask(asked)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // A place that can't be read, the last one used since deleted say, still leaves the others to pick from.
                if (asked == null) throw e
                ask(null)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            unread = IssueUnavailable.from(e).sentence(draft.tracker, name)
        }
    }
    val held = read?.takeIf { it.tracker == draft.tracker }
    val own = held?.takeIf { it.place == asked }?.filters
    val (noun, places) = placesOf(draft.tracker, held?.filters)
    val at = draft.placeIn(places)
    // The one place there is becomes the pick, so its labels are read.
    LaunchedEffect(at) { if (at != null && at != draft.place) model.draft = draft.copy(place = at) }
    DisposableEffect(Unit) {
        onDispose {
            if (model.draft?.empty != false) {
                model.draft = null
                model.refusal = null
            }
        }
    }
    // Left mid-way, a refusal would have nowhere to be said.
    BackHandler(busy) {}

    val ready = !busy && draft.title.isNotBlank() && held != null && (at != null || places.isEmpty())
    val failed = model.refusal?.let { e ->
        if (IssueUnavailable.unanswered(e)) "$name didn't answer, so this may have been created. Look there before you try again."
        else IssueUnavailable.from(e).sentence(draft.tracker, name)
    }

    Column(Modifier.fillMaxSize().background(Dray.card).statusBarsPadding().navigationBarsPadding().imePadding()) {
        Bar("New issue", { if (!busy) back() }) {
            if (busy) Spinner() else SmallPill("Create", enabled = ready) { model.file(server, draft, at) }
        }
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(top = 12.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            PickCard {
                var open by remember { mutableStateOf(false) }
                Box {
                    PickRow("Tracker", Modifier.clickable(enabled = !busy) { open = true }) {
                        TrackerIcon(draft.tracker, view.plugin(draft.tracker)?.icon, name, 18.dp)
                        Value(name)
                    }
                    Box(Modifier.align(Alignment.BottomEnd).padding(end = 14.dp)) {
                        DropdownMenu(open, { open = false }, Modifier.widthIn(min = 220.dp), containerColor = Dray.tile, shape = RoundedCornerShape(Dray.Radius.lg)) {
                            TrackerItems(server, view, rows, draft.tracker) {
                                open = false
                                if (it != draft.tracker) set(blank(it).copy(title = draft.title, body = draft.body))
                            }
                        }
                    }
                }
                if (places.isNotEmpty()) {
                    PickDivider()
                    PickMenu(noun, places.firstOrNull { it.id == at }?.name ?: "Choose", places.map { it.id to it.name }, at, pick = {
                        if (it != at) set(draft.copy(place = it, type = null, labels = emptyList()))
                    })
                }
            }
            PickCard {
                Words(draft.title, "Title", Dray.Font.headline, busy, single = true) { set(draft.copy(title = it)) }
                PickDivider()
                Words(draft.body, "Description", Dray.Font.body, busy, single = false) { set(draft.copy(body = it)) }
            }
            val types = own?.issueTypes.orEmpty()
            val labels = own?.labels.orEmpty()
            val ranked = view.priority(draft.tracker)
            if (types.isNotEmpty() || labels.isNotEmpty() || ranked) PickCard {
                if (types.isNotEmpty()) Options("Type", draft.type ?: "None", types, setOfNotNull(draft.type), busy) {
                    set(draft.copy(type = it.takeIf { t -> t != draft.type }))
                }
                if (ranked) {
                    if (types.isNotEmpty()) PickDivider()
                    PickMenu("Priority", if (draft.priority == "none") "None" else priorityLabels[draft.priority].orEmpty(),
                        priorities.map { it to priorityLabels[it].orEmpty() }, draft.priority, pick = { set(draft.copy(priority = it)) })
                }
                if (labels.isNotEmpty()) {
                    if (types.isNotEmpty() || ranked) PickDivider()
                    Options("Labels", draft.labels.joinToString(", ").ifEmpty { "None" }, labels, draft.labels.toSet(), busy, many = true) {
                        set(draft.copy(labels = if (it in draft.labels) draft.labels - it else draft.labels + it))
                    }
                }
            }
            (failed ?: unread)?.let { why ->
                ErrorLine(why)
                trackerPage(draft.tracker, at, model.heldUrl(server, draft.tracker))?.let { page ->
                    WideButton("Open $name", filled = false, icon = Icons.AutoMirrored.Filled.OpenInNew) { runCatching { uri.openUri(page) } }
                }
            }
        }
    }
}

/** A row's value and the mark of its menu, as [PickMenu] draws them. */
@Composable
private fun Value(text: String) {
    Text(text, Modifier.widthIn(max = 200.dp), style = Dray.Font.body.copy(color = Dray.secondary, textAlign = TextAlign.End), maxLines = 1, overflow = TextOverflow.Ellipsis)
    Icon(Icons.Filled.UnfoldMore, null, Modifier.size(16.dp), tint = Dray.tertiary)
}

/** A row of coloured choices. One taking [many] keeps its menu open between picks. */
@Composable
private fun Options(label: String, value: String, choices: List<TrackerLabel>, on: Set<String>, busy: Boolean, many: Boolean = false, pick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        PickRow(label, Modifier.clickable(enabled = !busy) { open = true }) { Value(value) }
        Box(Modifier.align(Alignment.BottomEnd).padding(end = 14.dp)) {
            DropdownMenu(open, { open = false }, Modifier.widthIn(min = 200.dp), containerColor = Dray.tile, shape = RoundedCornerShape(Dray.Radius.lg)) {
                for (c in choices) DropdownMenuItem(
                    text = { Text(c.name, style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    leadingIcon = { Box(Modifier.size(8.dp).clip(CircleShape).background(Color(trackerColor(c.color)))) },
                    trailingIcon = if (c.name in on) ({ Icon(Icons.Filled.Check, "Chosen", Modifier.size(18.dp), tint = Dray.text) }) else null,
                    onClick = { if (!many) open = false; pick(c.name) },
                )
            }
        }
    }
}

@Composable
private fun Words(value: String, hint: String, style: TextStyle, busy: Boolean, single: Boolean, change: (String) -> Unit) {
    Box(Modifier.fillMaxWidth().heightIn(min = if (single) 52.dp else 140.dp).padding(horizontal = 16.dp, vertical = 14.dp)) {
        if (value.isEmpty()) Text(hint, style = style.copy(color = Dray.tertiary))
        BasicTextField(
            value, change, Modifier.fillMaxWidth().heightIn(min = if (single) 24.dp else 112.dp).semantics { contentDescription = hint }, enabled = !busy, singleLine = single,
            textStyle = style, cursorBrush = SolidColor(Dray.text),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = if (single) ImeAction.Next else ImeAction.Default),
        )
    }
}
