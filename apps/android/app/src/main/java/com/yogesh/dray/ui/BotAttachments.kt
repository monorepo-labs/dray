package com.yogesh.dray.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.Attachment
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.model.Shot
import com.yogesh.dray.model.attachments
import com.yogesh.dray.model.matching
import com.yogesh.dray.model.mixed
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.Store
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.get
import com.yogesh.dray.wire.long
import com.yogesh.dray.wire.parseDate
import com.yogesh.dray.wire.shortAge
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

// A bot's attachments in its Tasks sheet: iOS's BotAttachments (BotMore.swift), the desktop's AttachmentsPanel.tsx.

/** How many the list opens on, and how many each Load more adds. */
private const val PAGE = 10

/** Past any log's end, and under 1e15 so it travels as a plain integer: the server reads from the file's end. */
private const val END = 999_999_999_999_999L

/**
 * Every picture and recording in a bot's chat, read back a page at a time through
 * `list_attachments`, newest session first. Held above the section so stepping into a recording
 * and back finds the list, its filter and how far it was read as they were.
 */
@Stable
class BotAttachmentsModel(private val store: Store, val server: String, private val chat: List<SessionKey>) {
    var items by mutableStateOf(listOf<Attachment>())
        private set
    /** `true` the reader's, `false` the agent's, null both. */
    var filter by mutableStateOf<Boolean?>(null)
    /** How many rows show: a page holds whole turns, so a read can bring more than asked. */
    var count by mutableIntStateOf(PAGE)
        private set
    var loading by mutableStateOf(false)
        private set
    var failed by mutableStateOf(false)
        private set
    /** Per session, where its next page ends; absent reads from the end. */
    private val cursors = mutableMapOf<String, Long>()
    /** Sessions read to their start. */
    private var done by mutableStateOf(setOf<String>())
    /** The first page is in, so a new message reads only the newest one again. */
    private var loaded = false

    val more: Boolean get() = matching(items, filter).size > count || chat.any { it.id !in done }

    /** Reads back, newest session first, until [count] rows match the filter or every log is read. */
    suspend fun fill() {
        if (loading || chat.isEmpty()) return
        loading = true
        failed = false
        try {
            for (key in chat) {
                while (matching(items, filter).size < count && key.id !in done) {
                    val (events, older) = page(key, cursors[key.id] ?: END)
                    val seen = items.map { it.id }.toSet()
                    items = items + read(events).filter { it.id !in seen }
                    if (older != null) cursors[key.id] = older else done = done + key.id
                }
                if (matching(items, filter).size >= count) break
            }
            loaded = true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            failed = true
        } finally {
            loading = false
        }
    }

    /** What arrived since the list was read: the newest session's newest page, ahead of the rest. */
    suspend fun refresh() {
        if (!loaded) return fill()
        val key = chat.firstOrNull() ?: return
        if (loading) return
        val (events, _) = try { page(key, END) } catch (e: CancellationException) { throw e } catch (e: Exception) { return }
        val seen = items.map { it.id }.toSet()
        val fresh = read(events).filter { it.id !in seen }
        items = fresh + items
        count += fresh.size
    }

    /** Load more, or a retry of the page that failed rather than asking for one more. */
    suspend fun loadMore() {
        if (!failed) count += PAGE
        fill()
    }

    /** The media lines written before `before`, and where the page above them ends; null at the log's start. */
    private suspend fun page(key: SessionKey, before: Long): Pair<List<AgentEvent>, Long?> {
        val reply = store.call(key.server, "list_attachments", com.yogesh.dray.wire.jsonOf("sessionId" to key.id, "before" to before, "limit" to PAGE))
        return AgentEvent.list(reply["events"]) to reply["olderBefore"].long
    }

    /** The page's media, the held chat's events naming the files a call read. */
    private fun read(events: List<AgentEvent>): List<Attachment> =
        attachments(events, named = chat.flatMap { store.transcripts[it]?.events.orEmpty() })
}

/** The attachments of a bot's chat ([chat] newest session first), read again on each new event and on a reconnect. */
@Composable
fun rememberBotAttachments(server: String, chat: List<SessionKey>): BotAttachmentsModel {
    val store = LocalStore.current
    val model = remember(server, chat) { BotAttachmentsModel(store, server, chat) }
    val newest = chat.firstOrNull()?.let { store.transcripts[it]?.events?.lastOrNull()?.id }
    val up = store.serverState[server] == ConnState.Connected
    // A first read that failed is tried again; one that worked picks up what the bot sent since.
    LaunchedEffect(model, newest, up) { model.refresh() }
    return model
}

/**
 * The Attachments section: a thumbnail, the name, who sent it and when, newest first. All, You and
 * AI show only where both sides sent some. A picture opens the viewer paging through the list's
 * pictures; a recording opens over the sheet ([play]). Drawn only once there is one, as the
 * sheet's other sections are.
 */
@Composable
fun BotAttachments(model: BotAttachmentsModel, openImages: (List<Shot>, Int) -> Unit, play: (Attachment) -> Unit) {
    val items = model.items
    if (items.isEmpty() && !model.failed) return
    val scope = rememberCoroutineScope()
    val filtered = matching(items, model.filter)
    val shown = filtered.take(model.count)
    val more = model.more

    CompositionLocalProvider(LocalImageServer provides model.server) {
        Column {
            Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 12.dp).heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
                // The Library's heading. A count only once every one is in, or it reads as the total and grows under Load more.
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Attachments", style = Dray.Font.footnote.copy(color = Dray.secondary))
                    if (!more && filtered.size > 1) Text("${filtered.size}", style = Dray.Font.footnote.copy(color = Dray.tertiary))
                }
                if (mixed(items)) Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    for ((label, value) in listOf("All" to null, "You" to true, "AI" to false)) {
                        val on = model.filter == value
                        Text(
                            label,
                            Modifier.clip(RoundedCornerShape(Dray.Radius.sm))
                                .clickable(role = Role.Tab) {
                                    model.filter = value
                                    // A filter can leave fewer than a page in hand: read on until it holds one.
                                    scope.launch { model.fill() }
                                }
                                .semantics { selected = on }
                                .padding(horizontal = 8.dp, vertical = 8.dp),
                            style = Dray.Font.footnote.copy(color = if (on) Dray.text else Dray.secondary),
                        )
                    }
                }
            }
            // With older history unread, "none" would be a claim about the whole chat that Load more could disprove.
            if (shown.isEmpty() && !model.failed) Text(
                if (more) "None in recent messages." else "None yet.",
                Modifier.padding(horizontal = 12.dp, vertical = 12.dp), style = Dray.Font.subhead.copy(color = Dray.secondary),
            )
            for (item in shown) AttachmentRow(item) {
                if (item.video != null) return@AttachmentRow play(item)
                val pictures = shown.filter { it.image != null }
                val shots = pictures.map { Shot(it.image!!, if (it.byYou) "Attached" else "Image", it.name) }
                openImages(shots, pictures.indexOfFirst { it.id == item.id }.coerceAtLeast(0))
            }
            if (more || model.failed) Row(
                Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(Dray.Radius.md))
                    .clickable(enabled = !model.loading) { scope.launch { model.loadMore() } }.padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(Modifier.size(36.dp), contentAlignment = Alignment.Center) {
                    if (model.loading) CircularProgressIndicator(Modifier.size(16.dp), color = Dray.secondary, strokeWidth = 2.dp)
                    else Icon(Icons.Filled.Add, null, Modifier.size(16.dp), tint = Dray.secondary)
                }
                Text(
                    when {
                        model.loading -> "Loading…"
                        model.failed -> "Couldn't load ${if (items.isEmpty()) "attachments" else "more"}. Try again"
                        else -> "Load more"
                    },
                    style = Dray.Font.body.copy(color = Dray.secondary),
                )
            }
        }
    }
}

@Composable
private fun AttachmentRow(item: Attachment, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(RoundedCornerShape(Dray.Radius.md))
            .clickable(onClickLabel = "${if (item.video == null) "Open" else "Play"} ${item.name}", onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(Modifier.size(36.dp).clip(RoundedCornerShape(Dray.Radius.sm)).background(Dray.raised), contentAlignment = Alignment.Center) {
            if (item.image != null) RemoteImage(item.image, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else Icon(Icons.Filled.PlayArrow, null, Modifier.size(16.dp), tint = Dray.secondary)
        }
        Column(Modifier.weight(1f)) {
            Text(item.name, style = Dray.Font.body, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
            // The filters' own words, so a row says which one it falls under.
            Text(if (item.byYou) "You" else if (item.video != null) "AI · Recording" else "AI", style = Dray.Font.footnote.copy(color = Dray.tertiary))
        }
        parseDate(item.at)?.let { Text(shortAge(it), style = Dray.Font.footnote.copy(color = Dray.tertiary)) }
    }
}

/** A recording, over the Tasks sheet in place of its list, as a Library video opens. `/file` serves recordings as they are. */
@Composable
fun AttachmentVideo(server: String, item: Attachment, back: () -> Unit) {
    Column {
        Row(Modifier.fillMaxWidth().padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = Dray.text) }
            Text(item.name, Modifier.weight(1f), style = Dray.Font.headline, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.padding(horizontal = 12.dp).padding(top = 8.dp)) {
            CompositionLocalProvider(LocalImageServer provides server) { RecordingPlayer(item.video ?: return@CompositionLocalProvider) }
        }
    }
}
