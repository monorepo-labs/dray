package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG
import com.yogesh.dray.model.Integrations
import com.yogesh.dray.model.OnIssues
import com.yogesh.dray.model.TrackerField
import com.yogesh.dray.model.TrackerOffer
import com.yogesh.dray.model.accountPlace
import com.yogesh.dray.model.openOrClosed
import com.yogesh.dray.model.trackerOffer
import com.yogesh.dray.model.trackerOffers
import com.yogesh.dray.store.trackerServer
import com.yogesh.dray.wire.ImageRef
import java.util.Base64
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// The desktop's components/trackers, restated: the trackers on the Issues page, the ones to add,
// and the one sheet a tracker is signed in to on.

/** Settings › Integrations: what is listed first is what the Issues page offers. [added] hears of one put on it. */
@Composable
fun TrackerSettings(back: () -> Unit, added: (String) -> Unit = {}) {
    val store = LocalStore.current
    val model = store.issues
    val server = store.trackerServer
    val view = server?.let { model.integrations[it] }
    LaunchedEffect(server) { server?.let { model.readIntegrations(it) } }
    SettingsPage("Integrations", back) {
        if (server == null) return@SettingsPage
        if (view == null) {
            if (model.integrationsFailed[server] == true) ErrorLine("Couldn't read your issue trackers.") else Spinner()
            return@SettingsPage
        }
        GitLabWatch(server, view)
        val on = view.onIssues
        if (on.isNotEmpty()) Section("On the Issues page") {
            Rows(on, { it.id }) { row, fail -> OnRow(server, view, row, fail) { added(row.id) } }
        }
        TrackersToAdd(server, view, added)
    }
}

/** glab's sign-ins take up to ten seconds to read, and the server answers without them rather than hold the others. */
@Composable
fun GitLabWatch(server: String, view: Integrations) {
    val model = LocalStore.current.issues
    LaunchedEffect(server, view.gitlabReading) {
        while (view.gitlabReading) {
            delay(5_000)
            model.readIntegrations(server)
        }
    }
}

/** The trackers there are to add: the Issues page's first screen, and Settings' second list. */
@Composable
fun TrackersToAdd(server: String, view: Integrations, added: (String) -> Unit) {
    val model = LocalStore.current.issues
    // Asked until a read lands: a first one can fail while the server is still starting.
    LaunchedEffect(server, view.managed) {
        while (view.managed) {
            try {
                model.readListings(server)
                break
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
            }
            delay(5_000)
        }
    }
    // Outlives the row added, which leaves this list before its call is through.
    val scope = rememberCoroutineScope()
    var asking by rememberSaveable { mutableStateOf<String?>(null) }
    val offers = trackerOffers(view, model.listings.orEmpty())
    if (offers.isNotEmpty()) Section("Add a tracker") {
        Rows(offers, { it.id }) { offer, fail -> OfferRow(server, offer, scope, fail, ask = { asking = offer.id }) { added(offer.id) } }
    }
    asking?.let { id -> ConnectTracker(server, view, id, { asking = null }) { added(id) } }
}

/** Rows on one card, with what the last one refused said under it. */
@Composable
private fun <T> Rows(rows: List<T>, id: (T) -> String, row: @Composable ColumnScope.(T, (String?) -> Unit) -> Unit) {
    val failed = remember { mutableStateMapOf<String, String>() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        RowGroup {
            rows.forEachIndexed { i, r ->
                if (i > 0) RowDivider(inset = 48.dp)
                androidx.compose.runtime.key(id(r)) { row(r) { why -> if (why == null) failed.remove(id(r)) else failed[id(r)] = why } }
            }
        }
        for (r in rows) failed[id(r)]?.let { ErrorLine(it) }
    }
}

/** A tracker on the Issues page: its mark, its workspace, whose sign-in it is, and ⋯ to take it off. */
@Composable
private fun OnRow(server: String, view: Integrations, row: OnIssues, fail: (String?) -> Unit, connected: () -> Unit) {
    val model = LocalStore.current.issues
    val offer = trackerOffer(view, model.listings.orEmpty(), row.id)
    var connecting by rememberSaveable { mutableStateOf(false) }
    val broken = row.signedOut || model.refused[server to row.id] == true
    ActionRow({ TrackerIcon(row.id, offer.icon, offer.name) }, offer.name, detail = row.account?.let { accountPlace(row.id, offer.name, it) },
        onClick = if (broken) ({ connecting = true }) else null) {
        if (broken) SignedOutMark()
        row.account?.let { a -> Box(Modifier.semantics { contentDescription = a.userName }) { Avatar(null, 24, a.userName) } }
        // An older server can't take GitHub off, so there is nothing to offer.
        if (view.managed || !openOrClosed(row.id)) TrackerMenu(server, offer, fail, connect = { connecting = true }.takeIf { broken }, on = true)
    }
    if (connecting) ConnectTracker(server, view, row.id, { connecting = false }, connected)
}

/** A tracker to add: a tap signs in to it, or puts one already signed in straight on the page. */
@Composable
private fun OfferRow(server: String, offer: TrackerOffer, scope: CoroutineScope, fail: (String?) -> Unit, ask: () -> Unit, added: () -> Unit) {
    val model = LocalStore.current.issues
    var busy by remember { mutableStateOf(false) }
    ActionRow({ TrackerIcon(offer.id, offer.icon, offer.name) }, offer.name, onClick = if (busy || offer.reading) null else ({
        if (!offer.signedIn) ask()
        else {
            busy = true
            scope.launch {
                val why = failure { model.use(server, offer.id) }
                busy = false
                fail(why)
                if (why == null) added()
            }
        }
    })) {
        if (offer.plugin != null) TrackerMenu(server, offer, fail)
        if (busy || offer.reading) Spinner() else Icon(Icons.Filled.Add, "Add ${offer.name}", Modifier.size(20.dp), tint = Dray.secondary)
    }
}

/** Runs [call], answering why it was refused, or null. */
private suspend fun failure(call: suspend () -> Unit): String? = try {
    call()
    null
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    e.message ?: "Couldn't change it"
}

/** ⋯ on a tracker: Update plugin where its listing moved on, Disconnect, and Remove plugin. */
@Composable
private fun TrackerMenu(server: String, offer: TrackerOffer, fail: (String?) -> Unit, connect: (() -> Unit)? = null, on: Boolean = false) {
    val model = LocalStore.current.issues
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    // The verb asked for and what it does, waiting on a yes.
    var asking by remember { mutableStateOf<Pair<String, suspend () -> Unit>?>(null) }
    fun run(job: suspend () -> Unit) {
        busy = true
        fail(null)
        scope.launch {
            fail(failure(job))
            busy = false
        }
    }
    if (busy) return Spinner()
    Box {
        IconButton({ open = true }, Modifier.size(32.dp)) { Icon(Icons.Filled.MoreHoriz, "${offer.name} options", Modifier.size(20.dp), tint = Dray.secondary) }
        DropdownMenu(open, { open = false }, Modifier.widthIn(min = 180.dp), containerColor = Dray.tile, shape = RoundedCornerShape(Dray.Radius.lg)) {
            @Composable fun item(label: String, color: Color = Dray.text, act: () -> Unit) =
                DropdownMenuItem(text = { Text(label, style = Dray.Font.body.copy(color = color)) }, onClick = { open = false; act() })
            connect?.let { item("Connect", act = it) }
            if (offer.behind) item("Update plugin") { run { model.install(server, offer.listing!!) } }
            if (on) item("Disconnect", Dray.destructive) { asking = "Disconnect" to { model.disconnect(server, offer.id) } }
            if (offer.plugin != null) item("Remove plugin", Dray.destructive) { asking = "Remove" to { model.removePlugin(server, offer.id) } }
        }
    }
    asking?.let { (verb, job) ->
        AlertDialog(
            onDismissRequest = { asking = null },
            containerColor = Dray.card,
            title = { Text("$verb ${offer.name}?", style = Dray.Font.headline) },
            confirmButton = { TextButton({ asking = null; run(job) }) { Text(verb, color = Dray.destructive) } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel", color = Dray.secondary) } },
        )
    }
}

@Composable
private fun SignedOutMark() = Icon(Icons.Outlined.ErrorOutline, "Signed out", Modifier.size(20.dp), tint = Dray.destructive)

/**
 * The Issues page's title: the tracker on it, and the way to another. It lists only what is on
 * Issues, a mark by one whose sign-in stopped working, then the way to add one.
 */
@Composable
fun TrackerSwitch(server: String, view: Integrations, here: OnIssues, modifier: Modifier = Modifier, pick: (String) -> Unit, add: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        Row(
            Modifier.clip(CircleShape).clickable { open = true }.semantics { contentDescription = "Tracker: ${view.name(here.id)}" }.padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TrackerIcon(here.id, view.plugin(here.id)?.icon, view.name(here.id))
            Text(view.name(here.id), Modifier.weight(1f, fill = false), style = Dray.Font.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Icon(Icons.Filled.KeyboardArrowDown, null, Modifier.size(18.dp), tint = Dray.tertiary)
        }
        DropdownMenu(open, { open = false }, Modifier.widthIn(min = 240.dp, max = 320.dp), containerColor = Dray.tile, shape = RoundedCornerShape(Dray.Radius.lg)) {
            TrackerItems(server, view, view.onIssues, here.id) { open = false; pick(it) }
            DropdownMenuItem(
                text = { Text("Add a tracker", style = Dray.Font.body) },
                leadingIcon = { Icon(Icons.Filled.Add, null, Modifier.size(20.dp), tint = Dray.secondary) },
                onClick = { open = false; add() },
            )
        }
    }
}

/** The trackers of a menu: each with its workspace, a mark where its sign-in stopped working and a check on the pick. */
@Composable
internal fun TrackerItems(server: String, view: Integrations, rows: List<OnIssues>, chosen: String, pick: (String) -> Unit) {
    val model = LocalStore.current.issues
    for (row in rows) DropdownMenuItem(
        text = {
            Column {
                Text(view.name(row.id), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
                row.account?.let { accountPlace(row.id, view.name(row.id), it) }?.let {
                    Text(it, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        },
        leadingIcon = { TrackerIcon(row.id, view.plugin(row.id)?.icon, view.name(row.id)) },
        trailingIcon = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (row.signedOut || model.refused[server to row.id] == true) SignedOutMark()
                if (row.id == chosen) Icon(Icons.Filled.Check, "Chosen", Modifier.size(20.dp), tint = Dray.text)
            }
        },
        onClick = { pick(row.id) },
    )
}

/** Linear's sign-in in a plugin's shape, so one form serves both. */
private val linearFields = listOf(TrackerField("key", "API key", secret = true, url = "https://linear.app/settings/account/security"))

/** GitHub and GitLab are read through their own CLI: the line that signs it in, and where to get it. */
private val clis = mapOf("github" to ("gh auth login" to "https://cli.github.com"), "gitlab" to ("glab auth login" to "https://gitlab.com/gitlab-org/cli#installation"))

/**
 * The one place a tracker is signed in to: `ConnectDialog.tsx`. A plugin says who made it, and one
 * not on the server yet is added before it asks for anything.
 */
@Composable
fun ConnectTracker(server: String, view: Integrations, id: String, close: () -> Unit, connected: () -> Unit) {
    val model = LocalStore.current.issues
    val scope = rememberCoroutineScope()
    val offer = trackerOffer(view, model.listings.orEmpty(), id)
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    fun run(done: () -> Unit, job: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            error = failure(job)
            busy = false
            if (error == null) done()
        }
    }
    val finish = { close(); connected() }
    val fields = if (id == "linear") linearFields else offer.plugin?.fields
    Sheet(close) {
        Row(Modifier.padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            TrackerIcon(id, offer.icon, offer.name, 24.dp)
            Column(Modifier.weight(1f)) {
                Text("Connect ${offer.name}", style = Dray.Font.headline)
                offer.maker?.author?.takeIf { it.isNotEmpty() }?.let { Text("by $it", style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
            offer.maker?.source?.takeIf { it.startsWith("https://") }?.let { source ->
                PageLink("Open the source of the ${offer.name} plugin", source)
            }
        }
        val cli = clis[id]
        when {
            cli != null -> {
                CliSignIn(cli.first, cli.second)
                error?.let { ErrorLine(it) }
                WideButton(if (busy) "Checking…" else "Check again", enabled = !busy) {
                    run(finish) { if (!model.recheck(server, id)) throw IllegalStateException("Not signed in to ${offer.name} yet.") }
                }
            }
            fields == null -> {
                error?.let { ErrorLine(it) }
                WideButton(if (busy) "Adding…" else "Add and continue", enabled = !busy && offer.listing != null) {
                    run({}) { model.install(server, offer.listing!!) }
                }
            }
            else -> SignInForm(fields, busy, error) { given -> run(finish) { model.connect(server, id, given) } }
        }
    }
}

@Composable
private fun CliSignIn(line: String, docs: String) {
    val context = LocalContext.current
    val uri = LocalUriHandler.current
    var copied by remember { mutableStateOf(false) }
    RowGroup {
        ActionRow(null, line, onClick = {
            (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText(line, line))
            copied = true
        }) { Icon(if (copied) Icons.Filled.Check else Icons.Outlined.ContentCopy, "Copy $line", Modifier.size(20.dp), tint = Dray.secondary) }
        RowDivider()
        ActionRow(null, "Get ${line.substringBefore(' ')}", onClick = { runCatching { uri.openUri(docs) } }) {
            Icon(Icons.AutoMirrored.Filled.OpenInNew, null, Modifier.size(20.dp), tint = Dray.secondary)
        }
    }
}

/** An icon opening [page], dimmed while there is none yet. */
@Composable
private fun PageLink(label: String, page: String?) {
    val uri = LocalUriHandler.current
    Icon(
        Icons.AutoMirrored.Filled.OpenInNew, label,
        Modifier.alpha(if (page != null) 1f else 0.45f).clip(CircleShape).clickable(enabled = page != null) { runCatching { uri.openUri(page!!) } }.padding(8.dp).size(18.dp),
        tint = Dray.secondary,
    )
}

/** What a tracker asks for, a field each under its label, with the page it is found on at the label's end. */
@Composable
private fun SignInForm(fields: List<TrackerField>, busy: Boolean, error: String?, connect: (Map<String, String>) -> Unit) {
    // Plain memory, never saved state: a key is not written down.
    val given = remember { mutableStateMapOf<String, String>() }
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    val ready = !busy && fields.none { !it.optional && given[it.id].isNullOrBlank() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    fields.forEachIndexed { i, field ->
        val waits = field.waits(fields, given)
        val page = field.page(given)
        Section(if (field.optional) "${field.label} (optional)" else field.label, action = {
            if (field.url != null) PageLink("Get ${field.label}", page)
        }) {
            RowGroup {
                Box(Modifier.alpha(if (waits) 0.45f else 1f).fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
                    BasicTextField(
                        given[field.id].orEmpty(), { given[field.id] = it },
                        Modifier.fillMaxWidth().semantics { contentDescription = field.label }.then(if (i == 0) Modifier.focusRequester(focus) else Modifier),
                        enabled = !busy && !waits, singleLine = true, textStyle = Dray.Font.body, cursorBrush = SolidColor(Dray.text),
                        // A password keyboard learns nothing, and no password manager offers to keep it.
                        visualTransformation = if (field.secret) PasswordVisualTransformation() else VisualTransformation.None,
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false,
                            keyboardType = if (field.secret) KeyboardType.Password else KeyboardType.Uri,
                            imeAction = if (i == fields.lastIndex) ImeAction.Done else ImeAction.Next,
                        ),
                        keyboardActions = KeyboardActions(onNext = { manager.moveFocus(FocusDirection.Down) }, onDone = { if (ready) connect(given.toMap()) }),
                    )
                }
            }
        }
    }
    error?.let { ErrorLine(it) }
    WideButton(if (busy) "Connecting…" else "Connect", enabled = ready) { connect(given.toMap()) }
}

private fun mark(box: Float, path: String) = box to PathParser().parsePathString(path).toPath()

/** `LinearIcon.tsx` and `GitLabIcon.tsx`, by the size of the box each is drawn in. */
private val marks = mapOf(
    "linear" to mark(100f, "M1.22541 61.5228c-.2225-.9485.90748-1.5459 1.59638-.857L38.3326 96.1793c.6889.6889.0915 1.8189-.857 1.5964C19.1583 93.4468 4.5532 78.8417 1.22541 61.5228ZM.00189135 46.8891c-.01764375.2833.08887215.5599.28957165.7606L52.3503 99.7085c.2007.2007.4773.3075.7606.2896 2.3692-.1476 4.6938-.46 6.9624-.9259.7645-.157 1.0301-1.0963.4782-1.6481L2.57595 39.4485c-.55186-.5519-1.49117-.2863-1.648174.4782-.465915 2.2686-.77832 4.5932-.92588465 6.9624ZM4.21093 29.7054c-.16649.3738-.08169.8106.20765 1.1l64.77602 64.776c.2894.2894.7262.3742 1.1.2077 1.7861-.7956 3.5171-1.6927 5.1855-2.684.5521-.328.6373-1.0867.1832-1.5407L8.43566 24.3367c-.45409-.4541-1.21271-.3689-1.54074.1832-.99132 1.6684-1.88843 3.3994-2.68399 5.1855ZM12.6587 18.074c-.3701-.3701-.393-.9637-.0443-1.3541C21.7795 6.45931 35.1114 0 49.9997 0 77.6142 0 100 22.3858 100 50c0 14.8883-6.4593 28.2202-16.7199 37.3856-.3903.3487-.984.3258-1.354-.0443L12.6587 18.074Z"),
    "gitlab" to mark(24f, "m23.6004 9.5927-.0337-.0862L20.3.9814a.851.851 0 0 0-.3362-.405.8748.8748 0 0 0-.9997.0539.8748.8748 0 0 0-.29.4399l-2.2055 6.748H7.5375l-2.2057-6.748a.8573.8573 0 0 0-.29-.4412.8748.8748 0 0 0-.9997-.0537.8585.8585 0 0 0-.3362.4049L.4332 9.5015l-.0325.0862a6.0657 6.0657 0 0 0 2.0119 7.0105l.0113.0087.03.0213 4.976 3.7264 2.462 1.8633 1.4995 1.1321a1.0085 1.0085 0 0 0 1.2197 0l1.4995-1.1321 2.4619-1.8633 5.006-3.7489.0125-.01a6.0682 6.0682 0 0 0 2.0094-7.003z"),
)

/** A tracker's mark: the built-in ones' own glyphs, a plugin's [icon], and its first letter where it ships none. `TrackerIcon.tsx`. */
@Composable
fun TrackerIcon(tracker: String, icon: String?, name: String, size: Dp = 20.dp) {
    if (tracker == "github") return GitHubMark(size, Dray.text)
    marks[tracker]?.let { (box, path) ->
        return Canvas(Modifier.size(size)) { scale(this.size.width / box, pivot = Offset.Zero) { drawPath(path, Dray.text) } }
    }
    val svg = remember(icon) { icon?.takeIf { it.startsWith("data:image/svg+xml;base64,") }?.let(::pluginSvg) }
    when {
        svg != null -> Canvas(Modifier.size(size)) {
            drawIntoCanvas { c -> svg.renderToCanvas(c.nativeCanvas, RenderOptions().viewPort(0f, 0f, this.size.width, this.size.height)) }
        }
        icon?.startsWith("data:image/png") == true -> RemoteImage(ImageRef(url = icon), Modifier.size(size))
        else -> Box(Modifier.size(size), Alignment.Center) { Text(name.take(1).uppercase(), style = Dray.Font.pill) }
    }
}

/** A plugin's own mark. Anybody can write one, so nothing in it but shapes is read, and one that won't parse is its letter. */
private fun pluginSvg(url: String): SVG? = runCatching {
    SVG.setInternalEntitiesEnabled(false)
    SVG.getFromString(Base64.getDecoder().decode(url.substringAfter(',')).decodeToString()).apply {
        // One with a size of its own but no box still has to fill ours.
        if (documentViewBox == null && documentWidth > 0 && documentHeight > 0) setDocumentViewBox(0f, 0f, documentWidth, documentHeight)
        setDocumentWidth("100%")
        setDocumentHeight("100%")
    }
}.getOrNull()
