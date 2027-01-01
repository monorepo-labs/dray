package com.yogesh.dray.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.SessionKey
import com.yogesh.dray.net.ConnState
import com.yogesh.dray.store.botChat
import com.yogesh.dray.store.botStartDraft
import com.yogesh.dray.store.startBotChat
import com.yogesh.dray.wire.Bot
import kotlinx.coroutines.launch

/**
 * A bot before its first message: its greeting, and a field aimed at its folder. The send starts
 * the chat, which `started` opens in its place. iOS's `BotStartView`, under the same orb dock.
 */
@Composable
fun BotStartScreen(server: String, bot: Bot, back: () -> Unit, started: (SessionKey) -> Unit) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    // Its words live in the drafts like a reply's, so dictation lands in them the same way.
    // Once its message is in, this page is still up a moment, and what is typed then is the chat's too.
    var chatOf by remember { mutableStateOf<SessionKey?>(null) }
    val draft = chatOf ?: botStartDraft(server, bot)
    val text = store.drafts[draft].orEmpty()
    val files = store.trays[draft]
    val written = (text.isNotBlank() || files.isNotEmpty()) && store.trays.ready(draft, server)
    var tapped by remember { mutableStateOf(false) }
    val sending = tapped || draft in store.sending
    var failed by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf(false) }
    val connected = store.serverState[server] == ConnState.Connected

    // A chat that opened meanwhile (another client wrote first) takes this page's place.
    val chat = store.botChat(server, bot).lastOrNull()
    LaunchedEffect(chat) { chat?.let(started) }
    // Leaving mid-recording keeps what was said in this bot's draft, as the reply dock does; the mic never outlives its controls.
    androidx.compose.runtime.DisposableEffect(draft) {
        onDispose {
            if (com.yogesh.dray.voice.Dictations.state(draft) == com.yogesh.dray.voice.Dictation.Recording) {
                com.yogesh.dray.voice.Dictations.stop(store, draft)
            }
        }
    }

    fun send() {
        val words = text.trim()
        if (!written || sending || !connected) return
        tapped = true
        failed = null
        scope.launch {
            try {
                val key = store.startBotChat(server, bot, words, files)
                chatOf = key
                started(key)
            } catch (e: Exception) {
                failed = e.message ?: "The server didn't answer."
                tapped = false
            }
        }
    }

    Column(Modifier.fillMaxSize().background(Dray.page).statusBarsPadding().navigationBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().height(60.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = Dray.text) }
            BotTitle(bot) { editing = true }
        }
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState(), reverseScrolling = true).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom),
        ) {
            for (line in bot.greeting ?: listOfNotNull(bot.welcome)) ReplyBubble(line)
        }
        VoiceDock(
            sending = sending,
            ready = written && connected && !sending,
            failure = failed?.let { "Couldn't send. ${sentence(it)}" },
            clearFailure = { failed = null },
            start = ::send,
            picks = { tools -> PicksRow(tools) { tools.keyboard?.invoke() } },
            uploadTo = server,
            draft = draft,
            words = DockWords.Reply,
            covers = false,
        )
    }
    if (editing) BotSheet(editing = server to bot, close = { editing = false })
}
