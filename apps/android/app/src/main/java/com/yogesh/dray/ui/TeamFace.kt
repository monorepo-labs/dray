package com.yogesh.dray.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.yogesh.dray.net.http
import com.yogesh.dray.wire.AgentEvent
import com.yogesh.dray.wire.Payload
import com.yogesh.dray.wire.Team
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Request

/** The team of the server whose transcript or list is on screen (#1742), for faces deep in it. */
val LocalTeam = compositionLocalOf<Team?> { null }

/** Who wrote the chat on screen's prompts, `""` for the owner: faces show only past one person. */
val LocalChatAuthors = compositionLocalOf<Set<String>?> { null }

/** Every person who wrote a prompt among `events`, `""` for one with no author (the owner). */
fun promptAuthors(events: List<AgentEvent>): Set<String> =
    events.mapNotNull { (it.payload as? Payload.UserMessage)?.takeIf { p -> p.fromId == null && !p.kickoff } }
        .map { it.authorId ?: "" }
        .toSet()

/** Pictures already fetched, by URL: a face repeats down a chat. */
private val pictures = mutableMapOf<String, ImageBitmap>()

/**
 * A teammate's face beside what they did (#1742): above their message, after a task they started.
 * Draws nothing on a server of one, and nothing for the reader's own, so a team only adds faces
 * where someone else acted.
 */
@Composable
fun TeamFace(userId: String?, label: Boolean = false, size: Dp = 18.dp) {
    val team = LocalTeam.current ?: return
    if (!team.shared || team.isMe(userId)) return
    val member = team.member(userId) ?: return
    if (!label) return Face(member.name, member.image, size)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Face(member.name, member.image, size)
        Text(member.name, style = Dray.Font.footnote.copy(color = Dray.tertiary))
    }
}

/**
 * A message with its teammate's face beside the bubble's foot, on its own side, the way a group
 * chat draws who is talking (#1742). Just [content] for the reader's own, a relayed message
 * (`shown` false), or a server of one.
 */
@Composable
fun WithTeamFace(userId: String?, shown: Boolean = true, content: @Composable () -> Unit) {
    val team = LocalTeam.current
    val authors = LocalChatAuthors.current?.map { it.ifEmpty { team?.ownerId ?: "" } }?.toSet()
    val many = authors == null || authors.size > 1
    val member = team?.takeIf { shown && many && it.shared && !it.isMe(userId) }?.member(userId)
    if (member == null) return content()
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(GAP)) {
        Box(Modifier.weight(1f)) { content() }
        Face(member.name, member.image, FACE)
    }
}

private val FACE = 30.dp
private val GAP = 8.dp

/** A round picture, or the name's initial while there is none. */
@Composable
fun Face(name: String, image: String?, size: Dp) {
    var picture by remember(image) { mutableStateOf(image?.let { pictures[it] }) }
    LaunchedEffect(image) {
        if (image == null || picture != null) return@LaunchedEffect
        picture = withContext(Dispatchers.IO) {
            runCatching {
                http.newCall(Request.Builder().url(image).build()).execute().use { r ->
                    r.body?.bytes()?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
                }
            }.getOrNull()
        }?.also { pictures[image] = it }
    }
    Box(Modifier.size(size).clip(CircleShape).background(Dray.sent.copy(alpha = 0.35f)), contentAlignment = Alignment.Center) {
        val shown = picture
        if (shown != null) {
            Image(shown, null, Modifier.size(size), contentScale = ContentScale.Crop)
        } else {
            Text(name.take(1).uppercase(), style = Dray.Font.footnote.copy(color = Dray.onSent, fontSize = (size.value * 0.55f).sp))
        }
    }
}
