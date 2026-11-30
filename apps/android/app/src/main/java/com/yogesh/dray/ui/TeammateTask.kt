package com.yogesh.dray.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import com.yogesh.dray.wire.TeamMember

/** In the reply dock's place under a teammate's task (#1742): whose it is, and that it is theirs to write to. */
@Composable
fun TeammateTask(member: TeamMember) {
    Row(
        Modifier.fillMaxWidth().navigationBarsPadding().padding(12.dp)
            .clip(RoundedCornerShape(Dray.Radius.xl)).background(Dray.sent.copy(alpha = 0.12f))
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Face(member.name, member.image, 22.dp)
        val first = member.name.trim().split(Regex("\\s+")).firstOrNull()?.ifEmpty { null } ?: "they"
        Text("${member.name}'s task. You can follow it, but only $first can send to it.", style = Dray.Font.subhead.copy(color = Dray.tertiary))
    }
}
