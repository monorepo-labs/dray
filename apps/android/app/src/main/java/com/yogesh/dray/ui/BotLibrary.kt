package com.yogesh.dray.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.util.Base64
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Article
import androidx.compose.material.icons.automirrored.filled.InsertDriveFile
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.FilterAlt
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Movie
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.DeleteOutline
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.LibraryEntry
import com.yogesh.dray.model.LibraryGroup
import com.yogesh.dray.model.LibraryKind
import com.yogesh.dray.model.Shot
import com.yogesh.dray.model.groupsIn
import com.yogesh.dray.model.libraryEntries
import com.yogesh.dray.model.narrow
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.Store
import com.yogesh.dray.store.library
import com.yogesh.dray.store.readDoc
import com.yogesh.dray.store.removeLibraryItem
import com.yogesh.dray.store.saveDoc
import com.yogesh.dray.store.setLibraryPinned
import com.yogesh.dray.wire.ImageRef
import com.yogesh.dray.wire.Library
import com.yogesh.dray.wire.jsonOf
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.shortAge
import com.yogesh.dray.wire.str
import com.yogesh.dray.wire.get
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// A bot's Library (#1741) in its Tasks sheet: the desktop's LibrarySection.tsx and useLibrary.ts.

/** Past this many items the section grows search and a filter, and shows this many at a time behind Load more. */
private const val PAGE = 10

/**
 * One bot's Library, read on open, on every `library_changed`, on a reconnect and once a minute,
 * as the desktop reads it. Search, filter and how many rows show live here, so stepping into a doc
 * and back finds them as they were. Pin and remove answer whether they went through; one that
 * fails leaves its reason in [error] until the next succeeds.
 */
@Stable
class BotLibraryModel(private val store: Store, val server: String, val botId: String) {
    var library by mutableStateOf<Library?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    val entries by derivedStateOf { library?.let(::libraryEntries).orEmpty() }
    var query by mutableStateOf("")
    var searching by mutableStateOf(false)
    var filter by mutableStateOf<LibraryGroup?>(null)
    var shown by mutableIntStateOf(PAGE)
    /** The clock row ages are read against, ticking once a minute. */
    var now by mutableLongStateOf(System.currentTimeMillis())
        internal set

    suspend fun read() {
        store.library(server, botId)?.let { library = it }
    }

    suspend fun setPinned(e: LibraryEntry, pinned: Boolean) =
        act(if (pinned) "Couldn't pin it" else "Couldn't unpin it") { store.setLibraryPinned(server, botId, e.key, pinned) }

    suspend fun remove(e: LibraryEntry) = act("Couldn't remove it") { store.removeLibraryItem(server, botId, e.itemId ?: return@act) }

    private suspend fun act(failed: String, block: suspend () -> Unit): Boolean {
        val ok = try {
            block()
            error = null
            true
        } catch (e: Exception) {
            error = "$failed: ${sentence(e.message ?: "the server didn't answer.")}"
            false
        }
        read()
        return ok
    }
}

/** The Library of `botId` on `server`, kept fresh while the sheet is up. */
@Composable
fun rememberBotLibrary(server: String, botId: String): BotLibraryModel {
    val store = LocalStore.current
    val model = remember(server, botId) { BotLibraryModel(store, server, botId) }
    val revision = store.botState.libraryRevision[server] ?: 0
    val up = store.serverState[server] == ConnState.Connected
    LaunchedEffect(model, revision, up) {
        while (true) {
            model.read()
            delay(60_000)
        }
    }
    LaunchedEffect(model) {
        while (true) {
            model.now = System.currentTimeMillis()
            delay(60_000 - model.now % 60_000)
        }
    }
    return model
}

/**
 * The Library section: one row per doc or filed item, pinned on top. A tap opens it, a long press
 * offers Pin, Copy and Remove. Search and the filter show only past [PAGE] items, as does Load
 * more. Drawn only with something in it, as the desktop's More sections are.
 */
@Composable
fun BotLibrary(model: BotLibraryModel, open: (LibraryEntry) -> Unit) {
    val entries = model.entries
    if (entries.isEmpty()) return
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val big = entries.size > PAGE
    val groups = groupsIn(entries)
    val filterable = big && groups.size > 1
    val filter = model.filter?.takeIf { filterable && it in groups }
    val found = if (big) narrow(entries, filter, model.query) else entries
    val visible = found.take(model.shown)
    val searchOpen = big && (model.searching || model.query.isNotEmpty())

    Column {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, top = 12.dp).heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
            // The runs list's section heading, as Routines has it.
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Library", style = Dray.Font.footnote.copy(color = Dray.secondary))
                if (entries.size > 1) Text("${entries.size}", style = Dray.Font.footnote.copy(color = Dray.tertiary))
                // The pick is named beside the count, since the icon alone hides it.
                filter?.let { Text("· ${it.label}", style = Dray.Font.footnote) }
            }
            if (big) HeaderButton(Icons.Outlined.Search, "Search", searchOpen) { model.searching = !searchOpen }
            if (filterable) Box {
                var menu by remember { mutableStateOf(false) }
                HeaderButton(Icons.Filled.FilterAlt, "Filter", filter != null) { menu = true }
                DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 200.dp), containerColor = Dray.raised) {
                    for (g in listOf<LibraryGroup?>(null) + groups) DropdownMenuItem(
                        text = { Text(g?.label ?: "All", style = Dray.Font.body) },
                        leadingIcon = { Icon(groupIcon(g), null, Modifier.size(20.dp), tint = Dray.secondary) },
                        trailingIcon = if (g == filter) ({ Icon(Icons.Filled.Check, "Picked", Modifier.size(18.dp), tint = Dray.text) }) else null,
                        onClick = { menu = false; model.filter = g },
                    )
                }
            }
        }
        if (searchOpen) SearchField(model.query, "Search the library", close = { model.query = ""; model.searching = false }, inset = 4.dp) {
            model.query = it
        }
        model.error?.let {
            Text(it, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 4.dp), style = Dray.Font.footnote.copy(color = Dray.destructive))
        }
        if (visible.isEmpty()) Text("Nothing matches.", Modifier.padding(horizontal = 12.dp, vertical = 12.dp), style = Dray.Font.subhead.copy(color = Dray.secondary))
        for (e in visible) LibraryRow(
            e, model.now,
            onOpen = { open(e) },
            onPin = { scope.launch { if (!model.setPinned(e, !e.pinned)) haptics.performHapticFeedback(HapticFeedbackType.Reject) } },
            onRemove = if (e.filed) ({
                scope.launch { haptics.performHapticFeedback(if (model.remove(e)) HapticFeedbackType.Confirm else HapticFeedbackType.Reject) }
            }) else null,
        )
        if (found.size > visible.size) Row(
            Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(Dray.Radius.md)).clickable { model.shown += PAGE }.padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Tile { Icon(Icons.Filled.Add, null, Modifier.size(16.dp), tint = Dray.secondary) }
            Text("Load more", style = Dray.Font.body.copy(color = Dray.secondary))
        }
    }
}

/** A heading's icon button, lit while what it controls is on. */
@Composable
private fun HeaderButton(icon: ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
    Box(
        Modifier.size(40.dp).clip(CircleShape).clickable(onClickLabel = label, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) { Icon(icon, null, Modifier.size(20.dp), tint = if (on) Dray.text else Dray.secondary) }
}

/** The icon's tile: filled, on the sheet's card, as Attachments' tiles are. */
@Composable
private fun Tile(content: @Composable () -> Unit) {
    Box(Modifier.size(28.dp).clip(RoundedCornerShape(6.dp)).background(Dray.raised), contentAlignment = Alignment.Center) { content() }
}

private fun kindIcon(kind: LibraryKind): ImageVector = when (kind) {
    LibraryKind.Doc -> Icons.Filled.Description
    LibraryKind.Text -> Icons.AutoMirrored.Filled.Article
    LibraryKind.Image -> Icons.Filled.Image
    LibraryKind.Video -> Icons.Filled.Movie
    LibraryKind.Link -> Icons.Filled.Language
    LibraryKind.File -> Icons.AutoMirrored.Filled.InsertDriveFile
}

private fun groupIcon(group: LibraryGroup?): ImageVector = when (group) {
    null -> Icons.Filled.GridView
    LibraryGroup.Docs -> Icons.Filled.Description
    LibraryGroup.Links -> Icons.Filled.Language
    LibraryGroup.Images -> Icons.Filled.Image
    LibraryGroup.Videos -> Icons.Filled.Movie
    LibraryGroup.Files -> Icons.AutoMirrored.Filled.InsertDriveFile
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun LibraryRow(e: LibraryEntry, now: Long, onOpen: () -> Unit, onPin: () -> Unit, onRemove: (() -> Unit)?) {
    val haptics = LocalHapticFeedback.current
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    val link = e.kind == LibraryKind.Link
    Box {
        Row(
            Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(Dray.Radius.md))
                .combinedClickable(onClickLabel = "Open ${e.name}", onClick = onOpen, onLongClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    menu = true
                })
                .padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Tile { Icon(kindIcon(e.kind), null, Modifier.size(16.dp), tint = Dray.secondary) }
            Text(e.name, Modifier.weight(1f), style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (e.pinned) Icon(Icons.Filled.PushPin, "Pinned", Modifier.size(12.dp), tint = Dray.tertiary)
                parseDate(e.at)?.let { Text(shortAge(it, now), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
            }
        }
        DropdownMenu(menu, { menu = false }, Modifier.widthIn(min = 250.dp, max = 320.dp), offset = DpOffset(20.dp, 0.dp), containerColor = Dray.raised) {
            // Where it lives, which the desktop shows on hover and a phone row has no room for.
            e.where?.let {
                Text(it, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 2, overflow = TextOverflow.Ellipsis)
                HorizontalDivider(color = Dray.border)
            }
            MenuAction(if (e.pinned) "Unpin" else "Pin", if (e.pinned) Icons.Filled.PushPin else Icons.Outlined.PushPin) { menu = false; onPin() }
            MenuAction(if (link) "Copy link" else "Copy path", Icons.Outlined.ContentCopy) {
                menu = false
                (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                    .setPrimaryClip(ClipData.newPlainText(if (link) "Link" else "Path", e.target))
            }
            // A file in `docs/` is the bot's to delete, so only what it filed comes out here.
            if (onRemove != null) {
                HorizontalDivider(color = Dray.border)
                MenuAction("Remove", Icons.Outlined.DeleteOutline, color = Dray.destructive) { menu = false; onRemove() }
            }
        }
    }
}

/**
 * What a tap on a row does: a link goes to the system browser, there being no browser in the app;
 * a Markdown doc or a video opens over the sheet ([view]); a picture opens in the image viewer;
 * anything else is shared out, the phone having no viewer for it.
 */
class LibraryOpener(
    val view: (LibraryEntry) -> Unit,
    val image: (Shot) -> Unit,
    val share: (LibraryEntry) -> Unit,
    val link: (String) -> Unit,
) {
    fun open(e: LibraryEntry) = when {
        e.kind == LibraryKind.Link -> link(e.target)
        com.yogesh.dray.model.isMarkdown(e.target) || e.kind == LibraryKind.Video -> view(e)
        e.kind == LibraryKind.Image -> image(Shot(ImageRef(path = e.target), "Image", e.name))
        else -> share(e)
    }
}

/** A [LibraryOpener] for the bot's chat: `image` hands the picture to the chat's own viewer. */
@Composable
fun rememberLibraryOpener(server: String, view: (LibraryEntry) -> Unit, image: (Shot) -> Unit): LibraryOpener {
    val store = LocalStore.current
    val uri = LocalUriHandler.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return LibraryOpener(
        view = view,
        image = image,
        link = { runCatching { uri.openUri(it) }.onFailure { store.lastError = "No app here opens that link." } },
        share = { e ->
            scope.launch {
                try {
                    val body = store.call(server, "read_file", jsonOf("path" to e.target))
                    val name = e.target.substringAfterLast('/')
                    val text = body["text"].str
                    val data = body["dataUrl"].str
                    when {
                        text != null -> shareFile(context, name, mimeOf(name, "text/plain")) { it.writeText(text) }
                        data != null -> shareFile(context, name, data.substringAfter("data:").substringBefore(';')) {
                            it.writeBytes(Base64.decode(data.substringAfter(","), Base64.DEFAULT))
                        }
                        else -> shareLink(context, e.name, e.target)
                    }
                } catch (x: Exception) {
                    // A file the server won't hand over whole (a PDF, an archive) still has a path to pass on.
                    shareLink(context, e.name, e.target)
                }
            }
        },
    )
}

private fun mimeOf(name: String, fallback: String): String =
    android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: fallback

/** A doc or a video, over the Tasks sheet in place of its list, as a routine opens. */
@Composable
fun LibraryView(server: String, entry: LibraryEntry, back: () -> Unit) {
    if (entry.kind == LibraryKind.Video) LibraryVideo(server, entry, back) else LibraryDoc(server, entry, back)
}

/** A bar with Back and the item's name, then whatever `actions` it carries. */
@Composable
private fun ViewBar(name: String, back: () -> Unit, actions: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = Dray.text) }
        Text(name, Modifier.weight(1f), style = Dray.Font.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
        actions()
    }
}

/** A video read through `read_file`, which is what lets the server's `/file` stream it. */
@Composable
private fun LibraryVideo(server: String, entry: LibraryEntry, back: () -> Unit) {
    val store = LocalStore.current
    var path by remember(entry.target) { mutableStateOf<String?>(null) }
    var error by remember(entry.target) { mutableStateOf<String?>(null) }
    LaunchedEffect(entry.target) {
        try {
            path = store.call(server, "read_file", jsonOf("path" to entry.target))["path"].str ?: entry.target
        } catch (e: Exception) {
            error = sentence(e.message ?: "Couldn't read it.")
        }
    }
    Column {
        ViewBar(entry.name, back)
        Box(Modifier.padding(horizontal = 12.dp).padding(top = 8.dp)) {
            when {
                error != null -> Text(error!!, style = Dray.Font.subhead.copy(color = Dray.destructive))
                path == null -> CircularProgressIndicator(Modifier.size(20.dp), color = Dray.secondary, strokeWidth = 2.dp)
                else -> CompositionLocalProvider(LocalImageServer provides server) { RecordingPlayer(path!!) }
            }
        }
    }
}

/**
 * A Markdown doc: Read draws it, Edit takes it as text, Save writes it back. Save sends the text
 * the editor opened on, and a file that moved meanwhile is not overwritten but said so, with
 * Reload to take the new text or Overwrite to keep the reader's. A doc the bot rewrites is read
 * again when the Library sees it move, unless the reader holds an edit.
 */
@Composable
private fun LibraryDoc(server: String, entry: LibraryEntry, back: () -> Unit) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val path = entry.target
    // The text as read, and the reader's edit of it; null is unedited.
    var base by remember(path) { mutableStateOf<String?>(null) }
    var draft by remember(path) { mutableStateOf<String?>(null) }
    var editing by remember(path) { mutableStateOf(false) }
    var stale by remember(path) { mutableStateOf(false) }
    var saving by remember(path) { mutableStateOf(false) }
    var error by remember(path) { mutableStateOf<String?>(null) }
    var revision by remember(path) { mutableIntStateOf(0) }
    val changed = draft != null && draft != base

    LaunchedEffect(path, entry.at, revision) {
        try {
            val text = store.readDoc(server, path)
            if (!changed) { base = text; draft = null; stale = false }
            else if (text != base) stale = true
            error = null
        } catch (e: Exception) {
            error = sentence(e.message ?: "Couldn't read it.")
        }
    }

    fun save(force: Boolean) {
        val text = draft ?: return
        saving = true
        scope.launch {
            try {
                if (store.saveDoc(server, path, text, if (force) null else base)) {
                    base = text; draft = null; stale = false; error = null
                    haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                } else {
                    stale = true
                    haptics.performHapticFeedback(HapticFeedbackType.Reject)
                }
            } catch (e: Exception) {
                error = "Couldn't save it: ${sentence(e.message ?: "the server didn't answer.")}"
                haptics.performHapticFeedback(HapticFeedbackType.Reject)
            }
            saving = false
        }
    }

    Column {
        ViewBar(entry.name, back) {
            if (changed) Box(
                Modifier.height(32.dp).clip(CircleShape).background(Dray.primary).clickable(enabled = !saving) { save(force = false) }.padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) {
                if (saving) CircularProgressIndicator(Modifier.size(16.dp), color = Dray.onPrimary, strokeWidth = 2.dp)
                else Text("Save", style = Dray.Font.footnoteStrong.copy(color = Dray.onPrimary))
            }
            if (base != null) IconButton({ editing = !editing }) {
                Icon(if (editing) Icons.AutoMirrored.Outlined.MenuBook else Icons.Outlined.Edit, if (editing) "Read" else "Edit", tint = Dray.secondary)
            }
            IconButton({ revision++ }) { Icon(Icons.Outlined.Refresh, "Reload", tint = Dray.secondary) }
        }
        if (stale) Row(
            Modifier.padding(horizontal = 12.dp, vertical = 4.dp).fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).background(Dray.raised)
                .padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Changed on disk since you opened it.", Modifier.weight(1f), style = Dray.Font.footnote.copy(color = Dray.accent))
            StripButton("Reload") { draft = null; stale = false; revision++ }
            StripButton("Overwrite") { save(force = true) }
        }
        error?.let { Text(it, Modifier.padding(horizontal = 12.dp, vertical = 4.dp), style = Dray.Font.footnote.copy(color = Dray.destructive)) }
        val text = draft ?: base
        Box(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(top = 8.dp)) {
            when {
                text == null -> if (error == null) CircularProgressIndicator(Modifier.size(20.dp), color = Dray.secondary, strokeWidth = 2.dp)
                editing -> BasicTextField(
                    text, { draft = it },
                    Modifier.fillMaxWidth().heightIn(min = 240.dp).clip(RoundedCornerShape(Dray.Radius.md)).background(Dray.raised).padding(12.dp)
                        .semantics { contentDescription = "Doc text" },
                    textStyle = Dray.Font.code.copy(fontSize = Dray.Font.footnote.fontSize, lineHeight = Dray.Font.footnote.lineHeight),
                    cursorBrush = SolidColor(Dray.text),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                )
                else -> SelectionContainer { MarkdownText(text) }
            }
        }
    }
}

@Composable
private fun StripButton(label: String, onClick: () -> Unit) {
    Text(
        label,
        Modifier.clip(RoundedCornerShape(Dray.Radius.sm)).clickable(onClick = onClick).padding(horizontal = 10.dp, vertical = 8.dp),
        style = Dray.Font.footnoteStrong,
    )
}
