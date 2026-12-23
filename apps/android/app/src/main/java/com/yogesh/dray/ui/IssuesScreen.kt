package com.yogesh.dray.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.outlined.FilterList
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.Integrations
import com.yogesh.dray.model.IssueFilters
import com.yogesh.dray.model.Issue
import com.yogesh.dray.model.TrackerLabel
import com.yogesh.dray.model.issueGroups
import com.yogesh.dray.model.matches
import com.yogesh.dray.model.openOrClosed
import com.yogesh.dray.model.trackerColor
import com.yogesh.dray.store.IssueQuery
import com.yogesh.dray.store.IssueTail
import com.yogesh.dray.store.trackerOr
import com.yogesh.dray.store.trackerServer
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.shortAge
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Issues.swift's page: every issue the reader could pick up, on whichever tracker is picked.

/**
 * The desktop's issues page on a phone. Its title is the tracker on it and the way to another;
 * whose issues are chips under it, and repository, team, project, type and label sit behind the
 * filter button. A row opens the issue. With no tracker on it, it is the ones to add. Draws the
 * last answer for the picks at once, from disk on a fresh launch, and reads behind it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun IssuesScreen(back: () -> Unit, addTracker: () -> Unit, newIssue: (server: String, place: String?) -> Unit, open: (server: String, issue: Issue) -> Unit) {
    val store = LocalStore.current
    val model = store.issues
    val picks = model.picks
    val live = store.trackerServer
    // Before any server is up, the last one read through stands in, so its answers draw.
    val server = store.trackerOr(model.home)
    val view = server?.let { model.integrations[it] }
    val here = view?.onPage(picks.tracker)
    val tracker = here?.id ?: picks.tracker

    var closed by rememberSaveable { mutableStateOf(false) }
    // One tracker's ids and names mean nothing on another.
    var team by rememberSaveable(tracker) { mutableStateOf<String?>(null) }
    var project by rememberSaveable(tracker) { mutableStateOf<String?>(null) }
    var label by rememberSaveable(tracker) { mutableStateOf<String?>(null) }
    var issueType by rememberSaveable(tracker) { mutableStateOf<String?>(null) }
    var text by rememberSaveable { mutableStateOf("") }
    var searching by rememberSaveable { mutableStateOf(false) }
    var settledOpen by rememberSaveable { mutableStateOf(false) }
    var filtering by remember { mutableStateOf(false) }
    var refreshing by remember { mutableStateOf(false) }
    var connecting by rememberSaveable { mutableStateOf(false) }
    val scope = rememberCoroutineScope()

    val github = tracker == "github"
    val flat = openOrClosed(tracker)
    val repo = picks.repo(tracker)
    // A server from before #2048 reads one repository at a time, so it keeps the old flow.
    val legacy = server != null && model.legacy[server] == true
    val needsRepo = legacy && github && repo.isEmpty()
    val allRepos = flat && repo.isEmpty() && !legacy
    val isPlugin = !flat && tracker != "linear"
    val scopes = when {
        github -> if (allRepos) listOf("involved", "assigned") else listOf("assigned", "all")
        tracker == "gitlab" -> listOf("assigned", "created", "all")
        isPlugin -> view?.plugin(tracker)?.scopes.orEmpty()
        else -> listOf("assigned", "created")
    }
    val scopePick = picks.scope(tracker, allRepos, scopes)
    val connected = here?.account != null
    val refused = server != null && model.refused[server to tracker] == true
    val q = server?.takeIf { connected }?.let { IssueQuery(it, tracker, scopePick, flat && closed, repo, team, project, label, issueType, text.trim()) }
    // What the labels and types belong to: a repository, or a plugin's project.
    val place = if (flat) repo else project.orEmpty().takeIf { isPlugin }.orEmpty()
    val filters = server?.takeIf { connected }?.let { model.filtersFor(it, tracker, place) }
    val list = q?.let { model.lists[it.key] ?: if (it.text.isNotEmpty()) model.lists[it.unsearched.key]?.filter { i -> i.matches(it.text) } else null }
    val error = q?.let { model.errors[it.key] }
    // Moved by a sign-in or a new issue, which reads the page again.
    val revision = live?.let { model.revision[it] } ?: 0

    LaunchedEffect(live) { live?.let { model.readIntegrations(it) } }
    if (live != null && view != null) GitLabWatch(live, view)
    LaunchedEffect(live, tracker, place, connected, revision) {
        if (live != null && connected) model.readFilters(live, tracker, place)
    }
    // Typing waits a beat, so a word is one read rather than one per letter.
    LaunchedEffect(q?.key, live, revision) {
        if (live == null || q == null || needsRepo) return@LaunchedEffect
        if (q.text.isNotEmpty()) delay(350)
        model.list(q, force = false, withSettled = settledOpen && !flat)
    }

    Column(Modifier.fillMaxSize().background(Dray.page).statusBarsPadding().navigationBarsPadding()) {
        Bar({
            if (here != null) TrackerSwitch(server, view, here, Modifier.weight(1f), pick = picks::pickTracker, add = addTracker)
            else Text("Issues", Modifier.weight(1f), style = Dray.Font.headline)
        }, back) {
            if (model.loading > 0 && list != null) {
                CircularProgressIndicator(Modifier.padding(end = 8.dp).size(16.dp), color = Dray.tertiary, strokeWidth = 2.dp)
            }
            if (connected) SearchButton(searching) { searching = true }
            if (connected && filters != null) {
                val any = when {
                    github -> repo.isNotEmpty() && (label != null || issueType != null)
                    flat || isPlugin -> project != null || label != null || issueType != null
                    else -> team != null || project != null
                }
                IconButton({ filtering = true }) {
                    Icon(if (any) Icons.Filled.FilterList else Icons.Outlined.FilterList, "Filters", tint = if (any) Dray.text else Dray.secondary)
                }
            }
            if (live != null && view?.onIssues.orEmpty().any { it.account != null && view!!.creates(it.id) }) {
                IconButton({ newIssue(live, (if (flat) repo else if (isPlugin) project else team)?.ifEmpty { null }) }) { Icon(Icons.Filled.Add, "New issue", tint = Dray.secondary) }
            }
        }
        if (searching && connected) SearchField(text, "Search issues", close = { text = ""; searching = false }) { text = it }
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = {
                refreshing = true
                scope.launch {
                    live?.let { s ->
                        model.readIntegrations(s)
                        if (q != null && !needsRepo) model.list(q, force = true, withSettled = settledOpen && !flat)
                    }
                    refreshing = false
                }
            },
            modifier = Modifier.weight(1f),
        ) {
            // Each list from its own top: another's place in a few hundred rows means nothing here.
            val spot = rememberSaveable(q?.key, saver = LazyListState.Saver) { LazyListState() }
            LazyColumn(Modifier.fillMaxSize(), spot, contentPadding = PaddingValues(bottom = 40.dp)) {
                when {
                    server == null && store.live.isEmpty() -> item("no-server") { Note("Connect a server to read its issue trackers.") }
                    server == null -> item("waiting") { Reading("Waiting for a server…") }
                    view == null -> item("no-integrations") {
                        if (model.integrationsFailed[server] == true) Note("Could not read which trackers ${store.name(server)} is connected to. Pull down to try again.")
                        else Reading()
                    }
                    here == null -> item("add") {
                        Box(Modifier.padding(horizontal = Dray.Space.l, vertical = Dray.Space.m)) { TrackersToAdd(server, view) { picks.pickTracker(it) } }
                    }
                    here.reading -> item("reading-tracker") { Reading() }
                    here.signedOut || q == null -> item("signed-out") {
                        Box(Modifier.padding(Dray.Space.l)) { WideButton("Connect ${view.name(tracker)}") { connecting = true } }
                    }
                    else -> {
                        item("scopes") {
                            Box(Modifier.padding(horizontal = Dray.Space.l, vertical = Dray.Space.s)) {
                                ChipRow {
                                    if (scopes.size > 1) items(scopes.size) { i ->
                                        val value = scopes[i]
                                        PickChip(Integrations.scopeTitle(value), scopePick == value) { picks.pickScope(tracker, allRepos, value) }
                                    }
                                    if (flat) {
                                        item { Box(Modifier.padding(horizontal = Dray.Space.xs, vertical = 8.dp).width(1.dp).height(20.dp).background(Dray.tile)) }
                                        item { PickChip("Open", !closed) { closed = false } }
                                        item { PickChip("Closed", closed) { closed = true } }
                                    }
                                }
                            }
                        }
                        content(view.name(tracker), flat, needsRepo, allRepos, filters, q, list, error, scopePick, settledOpen,
                            tail = model.tails[q.key], settledTail = model.settledTails[q.key], more = { model.more(q, it) },
                            connect = if (refused) ({ connecting = true }) else null,
                            pickRepo = { picks.pickRepo(tracker, it) },
                            toggleSettled = {
                                settledOpen = !settledOpen
                                if (settledOpen && model.settled[q.key] == null && live != null) scope.launch { model.listSettled(q) }
                            },
                            settled = model.settled[q.key],
                        ) { open(server, it) }
                    }
                }
            }
        }
    }

    if (connecting && server != null && view != null && here != null) ConnectTracker(server, view, tracker, { connecting = false }) {}
    if (filtering && connected && filters != null) {
        ModalBottomSheet({ filtering = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Dray.card) {
            PickSheet("Filters", done = { filtering = false }) {
                PickCard {
                    if (flat) {
                        val repos = filters.teams.map { it.id to it.name }
                        val all = if (github) "All repositories" else "All projects"
                        val face = repos.firstOrNull { it.first == repo }?.second ?: if (legacy && github) "Choose" else all
                        PickMenu(if (github) "Repository" else "Project", face, if (legacy && github) repos else listOf("" to all) + repos, repo, pick = {
                            picks.pickRepo(tracker, it)
                            label = null; issueType = null
                        })
                        TypeAndLabel(filters, issueType, label, { issueType = it }, { label = it })
                    } else if (isPlugin) {
                        if (filters.projects.isNotEmpty()) ProjectMenu(filters, project) { project = it; label = null; issueType = null }
                        TypeAndLabel(filters, issueType, label, { issueType = it }, { label = it })
                    } else {
                        PickMenu("Team", filters.teams.firstOrNull { it.id == team }?.name ?: "All teams",
                            listOf<Pair<String?, String>>(null to "All teams") + filters.teams.map { it.id to it.name }, team, pick = { team = it })
                        if (filters.projects.isNotEmpty()) {
                            PickDivider()
                            ProjectMenu(filters, project) { project = it }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ProjectMenu(filters: IssueFilters, project: String?, pick: (String?) -> Unit) =
    PickMenu("Project", filters.projects.firstOrNull { it.id == project }?.name ?: "All projects",
        listOf<Pair<String?, String>>(null to "All projects") + filters.projects.map { it.id to it.name }, project, pick = pick)

@Composable
private fun TypeAndLabel(filters: IssueFilters, type: String?, label: String?, pickType: (String?) -> Unit, pickLabel: (String?) -> Unit) {
    if (filters.issueTypes.isNotEmpty()) {
        PickDivider()
        PickMenu("Type", type ?: "Any type", listOf<Pair<String?, String>>(null to "Any type") + filters.issueTypes.map { it.name to it.name }, type, pick = pickType)
    }
    if (filters.labels.isNotEmpty()) {
        PickDivider()
        PickMenu("Label", label ?: "Any label", listOf<Pair<String?, String>>(null to "Any label") + filters.labels.map { it.name to it.name }, label, pick = pickLabel)
    }
}

private fun LazyListScope.content(
    name: String, flat: Boolean, needsRepo: Boolean, allRepos: Boolean, filters: IssueFilters?, q: IssueQuery, list: List<Issue>?,
    error: com.yogesh.dray.model.IssueUnavailable?, scope: String, settledOpen: Boolean,
    tail: IssueTail?, settledTail: IssueTail?, more: (settled: Boolean) -> Unit, connect: (() -> Unit)?,
    pickRepo: (String) -> Unit, toggleSettled: () -> Unit, settled: List<Issue>?, open: (Issue) -> Unit,
) {
    error?.let { e ->
        item("error") {
            Column(Modifier.padding(horizontal = Dray.Space.l, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(Dray.Space.m)) {
                ErrorLine(e.sentence(q.tracker, name))
                connect?.let { WideButton("Connect $name", onClick = it) }
            }
        }
    }
    if (needsRepo) {
        // An older server reads nothing until a repository is picked: the repositories are the empty state.
        if (filters == null) item("reading") { Reading() }
        for (r in filters?.teams.orEmpty()) item("repo-${r.id}") {
            Row(
                Modifier.fillMaxWidth().height(48.dp).clickable { pickRepo(r.id) }.padding(horizontal = 20.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Dray.Space.s),
            ) {
                Icon(Icons.AutoMirrored.Outlined.MenuBook, null, Modifier.size(18.dp), tint = Dray.tertiary)
                Text(r.name, Modifier.weight(1f), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        return
    }
    for (why in tail?.missing.orEmpty()) item("missing-$why") { Missing(why) }
    val scopeAll = scope != "assigned"
    when {
        list == null -> if (error == null) item("reading") { Reading() }
        flat -> for (i in list) item("i-${i.identifier}") { IssueRowView(i, scopeAll, showRepo = allRepos) { open(i) } }
        else -> grouped("open", list, scopeAll, open)
    }
    if (list != null) loadMore("open", tail, q.tracker, name) { more(false) }
    // Done and Cancelled start closed, and are read only once opened.
    if (!flat && list != null) {
        item("settled-toggle") {
            Row(
                Modifier.padding(start = 20.dp, top = Dray.Space.l).height(32.dp).clickable(onClick = toggleSettled),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text("Done and cancelled", style = Dray.Font.footnote.copy(color = Dray.tertiary))
                Icon(if (settledOpen) Icons.Filled.KeyboardArrowDown else Icons.AutoMirrored.Filled.KeyboardArrowRight, null, Modifier.size(16.dp), tint = Dray.tertiary)
            }
        }
        if (settledOpen) {
            when {
                settled == null && settledTail?.failed == null -> item("settled-reading") { Reading() }
                else -> {
                    for (why in settledTail?.missing.orEmpty()) item("settled-missing-$why") { Missing(why) }
                    grouped("settled", settled.orEmpty(), scopeAll, open)
                    loadMore("settled", settledTail, q.tracker, name) { more(true) }
                }
            }
        }
    }
}

private fun LazyListScope.grouped(prefix: String, list: List<Issue>, showAssignee: Boolean, open: (Issue) -> Unit) {
    for ((kind, title) in issueGroups) {
        val rows = list.filter { it.state.kind == kind }
        if (rows.isEmpty()) continue
        item("$prefix-h-$kind") {
            Row(Modifier.padding(start = 20.dp, top = Dray.Space.l, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                IssueStateGlyph(kind, null)
                Text(title, style = Dray.Font.footnote.copy(color = Dray.tertiary))
                Text("${rows.size}", style = Dray.Font.footnote.copy(color = Dray.dim))
            }
        }
        for (i in rows) item("$prefix-i-${i.identifier}") { IssueRowView(i, showAssignee) { open(i) } }
    }
}

/** Why part of a list isn't here, one GitLab host out of reach say, over the rest of it. */
@Composable
private fun Missing(why: String) =
    Text(why, Modifier.padding(horizontal = 20.dp, vertical = 4.dp), style = Dray.Font.footnote.copy(color = Dray.secondary))

/** The way to a list's next page, at its end, and why the last ask for one failed. */
private fun LazyListScope.loadMore(prefix: String, tail: IssueTail?, tracker: String, name: String, load: () -> Unit) {
    if (tail == null || (tail.next == null && tail.failed == null)) return
    item("$prefix-more") {
        Column {
            tail.failed?.let { e -> Box(Modifier.padding(horizontal = Dray.Space.s, vertical = 4.dp)) { ErrorLine(e.sentence(tracker, name)) } }
            Box(Modifier.fillMaxWidth().height(48.dp).clickable(enabled = !tail.loading, onClick = load), contentAlignment = Alignment.Center) {
                if (tail.loading) Spinner(18.dp)
                else Text(if (tail.failed != null) "Try again" else "Load more", style = Dray.Font.body.copy(color = Dray.link))
            }
        }
    }
}

/** One issue: its state, its title over its number, priority, labels and people. */
@Composable
private fun IssueRowView(issue: Issue, showAssignee: Boolean, showRepo: Boolean = false, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(onClick = onClick).padding(start = 20.dp, end = 16.dp, top = 10.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.padding(top = 3.dp)) { IssueStateGlyph(issue.state.kind, issue.state.color) }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(issue.title, style = Dray.Font.body.copy(color = Dray.text.copy(alpha = 0.88f)), maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                val foot = Dray.Font.footnote.copy(color = Dray.tertiary)
                Text(issue.short, style = foot, maxLines = 1)
                if (showRepo) issue.team?.let { Text(it.substringAfterLast('/'), style = foot, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                if (issue.priority != "none") PriorityGlyph(issue.priority)
                issue.issueType?.let { LabelDot(it) }
                for (l in issue.labels.take(2)) LabelDot(l)
                if (issue.pullRequests.isNotEmpty()) Text(issue.pullRequests.joinToString(" ") { "#$it" }.let { "PR $it" }, style = foot, maxLines = 1)
            }
        }
        // Whose it is sits under when it last moved, at the row's edge, as on a PR row.
        Column(Modifier.padding(top = 3.dp), horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(3.dp)) {
            parseDate(issue.updatedAt)?.let { Text(shortAge(it), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
            if (showAssignee) issue.assignee?.let { Avatar(it.avatar, 18, it.name) }
        }
    }
}

/** A label as its colour's dot and its name. */
@Composable
private fun LabelDot(label: TrackerLabel) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        Box(Modifier.size(7.dp).clip(RoundedCornerShape(50)).background(Color(trackerColor(label.color))))
        Text(label.name, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1)
    }
}

private val stateFallback = mapOf(
    "triage" to "#e2a336", "backlog" to "#bec2c8", "unstarted" to "#e2e2e2", "started" to "#f2c94c",
    "completed" to "#5e6ad2", "canceled" to "#95a2b3", "other" to "#bec2c8",
)

/** Linear's status mark: a ring, part-filled with progress, filled once done or cancelled, in the tracker's own colour. */
@Composable
fun IssueStateGlyph(kind: String, color: String?, size: Dp = 14.dp) {
    val tone = Color(trackerColor(color?.takeIf { it.isNotEmpty() } ?: stateFallback[kind].orEmpty()))
    Canvas(Modifier.size(size)) {
        val w = this.size.width
        val stroke = w * 0.11f
        when (kind) {
            "completed", "canceled" -> {
                drawCircle(tone)
                val mark = Stroke(w * 0.12f, cap = StrokeCap.Round)
                val ink = Color(0xFF0A0A0A)
                if (kind == "completed") {
                    drawLine(ink, Offset(w * 0.3f, w * 0.52f), Offset(w * 0.44f, w * 0.66f), mark.width, StrokeCap.Round)
                    drawLine(ink, Offset(w * 0.44f, w * 0.66f), Offset(w * 0.71f, w * 0.36f), mark.width, StrokeCap.Round)
                } else {
                    drawLine(ink, Offset(w * 0.34f, w * 0.34f), Offset(w * 0.66f, w * 0.66f), mark.width, StrokeCap.Round)
                    drawLine(ink, Offset(w * 0.66f, w * 0.34f), Offset(w * 0.34f, w * 0.66f), mark.width, StrokeCap.Round)
                }
            }
            else -> {
                drawCircle(tone, radius = (w - stroke) / 2, style = Stroke(
                    stroke, pathEffect = if (kind == "backlog") PathEffect.dashPathEffect(floatArrayOf(w * 0.14f, w * 0.11f)) else null,
                ))
                val fill = when (kind) { "triage" -> 0.25f; "started" -> 0.5f; else -> 0f }
                if (fill > 0) {
                    val inset = w * 0.25f
                    drawArc(tone, -90f, 360f * fill, useCenter = true, topLeft = Offset(inset, inset), size = Size(w - 2 * inset, w - 2 * inset))
                }
            }
        }
    }
}

/** Linear's priority: rising bars, urgent a filled square with its mark. */
@Composable
fun PriorityGlyph(priority: String, size: Dp = 13.dp) {
    Canvas(Modifier.size(size)) {
        val w = this.size.width
        if (priority == "urgent") {
            drawRoundRect(Dray.urgent, cornerRadius = androidx.compose.ui.geometry.CornerRadius(w * 0.2f))
            drawLine(Color(0xFF0A0A0A), Offset(w / 2, w * 0.22f), Offset(w / 2, w * 0.58f), w * 0.14f, StrokeCap.Round)
            drawCircle(Color(0xFF0A0A0A), w * 0.08f, Offset(w / 2, w * 0.77f))
            return@Canvas
        }
        val lit = when (priority) { "high" -> 3; "medium" -> 2; "low" -> 1; else -> 0 }
        if (lit == 0) {
            drawLine(Dray.tertiary, Offset(w * 0.2f, w / 2), Offset(w * 0.8f, w / 2), w * 0.14f, StrokeCap.Round)
            return@Canvas
        }
        val bar = w * 0.22f
        for (i in 0 until 3) {
            val h = w * (0.4f + 0.3f * i)
            drawRoundRect(
                if (i < lit) Dray.secondary else Dray.dim, Offset(i * (bar + w * 0.17f), w - h), Size(bar, h),
                androidx.compose.ui.geometry.CornerRadius(bar * 0.3f),
            )
        }
    }
}
