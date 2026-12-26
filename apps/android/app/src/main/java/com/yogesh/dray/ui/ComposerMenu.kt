package com.yogesh.dray.ui

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.Composer
import com.yogesh.dray.store.cachedSlashCommands
import com.yogesh.dray.store.searchFiles
import com.yogesh.dray.store.slashCommands
import com.yogesh.dray.store.warmFileIndex
import com.yogesh.dray.wire.FileMatch
import com.yogesh.dray.wire.SlashCommand
import kotlinx.coroutines.delay

/**
 * What the reply field's pickers read: the session's server, folder and the agent the next
 * message goes to. `files` is off in a bot's chat, whose folder holds its notes, not a project.
 */
data class MenuSource(val server: String, val cwd: String, val harness: String, val files: Boolean = true)

/** Said instead of an empty list once the agent has answered with none. The desktop's words. */
private const val NO_COMMANDS = "This agent publishes no slash commands"

/** Spaces out searches while typing fast; the search itself is quick, the round trip isn't. */
private const val DEBOUNCE_MS = 60L

/** A composer field's words and caret, tied to the draft they are kept in. The caret is what tells the pickers which token is being typed. */
internal class Words(val state: TextFieldState) {
    val value: TextFieldValue get() = TextFieldValue(state.text.toString(), state.selection)

    /** Puts a picker's edit in place. */
    fun take(v: TextFieldValue) = state.edit {
        replace(0, length, v.text)
        selection = v.selection
    }
}

/** Follows `text` when something else moves it (a send, dictation, a cancelled prompt put back) and says what is typed. */
@Composable
internal fun rememberWords(text: String, change: (String) -> Unit): Words {
    val words = remember { Words(TextFieldState(text)) }
    val say by rememberUpdatedState(change)
    // What was typed, oldest first, until the draft is drawn with it: one drawn a letter late must not undo that letter.
    val said = remember { ArrayDeque(listOf(text)) }
    LaunchedEffect(text) {
        val at = said.lastIndexOf(text)
        if (at >= 0) repeat(at) { said.removeFirst() }
        else {
            said.clear()
            said += text
            words.state.setTextAndPlaceCursorAtEnd(text)
        }
    }
    LaunchedEffect(words) {
        snapshotFlow { words.state.text.toString() }.collect {
            if (it != said.last()) {
                said += it
                say(it)
            }
        }
    }
    return words
}

/** The composers' text field. A picture or a file pasted into it, or sent by the keyboard, is attached. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun WordsField(words: Words, attach: Attach, modifier: Modifier) {
    val add by rememberUpdatedState(attach.add)
    val receive = remember {
        ReceiveContentListener { content ->
            val uris = mutableListOf<Uri>()
            content.consume { it.uri?.also(uris::add) != null }.also { add(uris) }
        }
    }
    BasicTextField(words.state, modifier.contentReceiver(receive), textStyle = Dray.Font.body, cursorBrush = SolidColor(Dray.text))
}

/**
 * The `/` and `@` pickers over the reply field, the desktop composer's: a leading `/` lists the
 * agent's commands, an `@` opening a word searches the project's files. A pick hands back the new
 * text and caret. Draws nothing while the caret is in neither.
 */
@Composable
internal fun ComposerMenu(source: MenuSource?, words: Words, fill: Color = Dray.card) {
    val store = LocalStore.current
    source ?: return
    // Read here and not by the caller, or each key would draw its whole sheet twice.
    val value = words.value
    val caret = value.selection.start
    // Mutually exclusive without arbitration: a `/` at position zero opens a token no `@` does.
    val slash = Composer.slashQuery(value.text, caret)
    val mention = if (source.files) Composer.mention(value.text, caret) else null

    var commands by remember(source) { mutableStateOf(cachedSlashCommands(source.server, source.cwd, source.harness)) }
    LaunchedEffect(source, slash != null) {
        if (slash != null && commands == null) commands = store.slashCommands(source.server, source.cwd, source.harness)
    }
    // Indexing walks the tree, so it starts with the folder, not with the first `@`.
    LaunchedEffect(source) { if (source.files) store.warmFileIndex(source.server, source.cwd) }

    var files by remember(source) { mutableStateOf(emptyList<FileMatch>()) }
    var showing by remember(source) { mutableStateOf(false) }
    val query = mention?.query
    LaunchedEffect(source, query) {
        if (query == null) { files = emptyList(); showing = false; return@LaunchedEffect }
        // A first read has nothing on screen to protect, so a fresh `@` opens without the wait.
        if (showing) delay(DEBOUNCE_MS)
        // A failed refresh keeps the list being read rather than emptying it.
        store.searchFiles(source.server, source.cwd, query)?.let { files = it; showing = true }
    }

    fun apply(edit: Composer.Edit) = words.take(TextFieldValue(edit.text, TextRange(edit.caret)))

    when {
        slash != null -> {
            val all = commands ?: return
            val matches = Composer.filterCommands(all, slash)
            if (all.isEmpty()) MenuBox(fill) { MenuNote(NO_COMMANDS) }
            else if (matches.isNotEmpty()) MenuBox(fill) {
                // A fresh list per query: kept, it holds its old row's place and the best match sits above it.
                LazyColumn(Modifier.heightIn(max = 232.dp), remember(slash) { LazyListState() }) {
                    items(matches, key = { it.name }) { c -> CommandRow(c) { apply(Composer.applyCommand(value.text, c.name)) } }
                }
            }
        }
        mention != null && files.isNotEmpty() -> MenuBox(fill) {
            LazyColumn(Modifier.heightIn(max = 232.dp), remember(files) { LazyListState() }) {
                items(files, key = { it.path }) { f -> FileRow(f) { apply(Composer.applyMention(value.text, mention, f.path)) } }
            }
        }
    }
}

@Composable
private fun MenuBox(fill: Color, content: @Composable () -> Unit) {
    val shape = RoundedCornerShape(Dray.Radius.lg)
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp).clip(shape).background(fill).border(1.dp, Dray.hairline, shape).padding(vertical = 4.dp)) {
        content()
    }
}

@Composable
private fun MenuNote(text: String) = Text(text, Modifier.padding(horizontal = 14.dp, vertical = 10.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))

/** `/name` and what it takes, its description under it. */
@Composable
private fun CommandRow(c: SlashCommand, onClick: () -> Unit) {
    Column(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("/${c.name}", Modifier.weight(1f, fill = false), style = Dray.Font.subhead, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (c.argumentHint.isNotBlank()) Text(c.argumentHint, style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (c.description.isNotBlank()) Text(c.description, style = Dray.Font.footnote.copy(color = Dray.secondary), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** The file's name first, its folder dim beside it. */
@Composable
private fun FileRow(f: FileMatch, onClick: () -> Unit) {
    val name = f.name.ifEmpty { f.path.substringAfterLast('/') }
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, style = Dray.Font.subhead, maxLines = 1)
        if (f.dir.isNotEmpty()) Text(f.dir, Modifier.weight(1f, fill = false), style = Dray.Font.footnote.copy(color = Dray.tertiary), maxLines = 1, overflow = TextOverflow.StartEllipsis)
    }
}
