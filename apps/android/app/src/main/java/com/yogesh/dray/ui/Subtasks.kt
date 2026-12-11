package com.yogesh.dray.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.yogesh.dray.model.SessionKey

// Subtasks.tsx (#2005), restated.

/** Rows drawn before "Show N more", as the Waiting on you card caps its own. */
private const val SUBTASK_ROWS_SHOWN = 2

/**
 * Above a task's composer while it has unsettled subtasks: the Waiting on you card's shape, a row
 * per subtask, so a task idle on its own subtask reads as waiting rather than stuck. Never in a bot's
 * chat, whose Tasks sheet lists them. A tap opens the subtask.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SubtasksCard(rows: List<SessionKey>, open: (SessionKey) -> Unit) {
    var all by remember { mutableStateOf(false) }
    if (rows.isEmpty()) return
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.lg)).border(1.dp, Dray.border, RoundedCornerShape(Dray.Radius.lg)).padding(4.dp)
            .animateContentSize(),
    ) {
        Row(Modifier.height(28.dp).padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Subtasks", style = Dray.Font.footnote.copy(color = Dray.secondary))
            if (rows.size > 1) Text("${rows.size}", Modifier.padding(start = 8.dp), style = Dray.Font.footnote.copy(color = Dray.tertiary))
        }
        for (k in rows.take(SUBTASK_ROWS_SHOWN)) SubtaskRow(k) { open(k) }
        if (rows.size > SUBTASK_ROWS_SHOWN) Text(
            "Show ${rows.size - SUBTASK_ROWS_SHOWN} more",
            Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).clickable { all = true }.padding(vertical = 8.dp),
            style = Dray.Font.footnote.copy(color = Dray.secondary), textAlign = TextAlign.Center,
        )
    }
    if (all) ModalBottomSheet({ all = false }, containerColor = Dray.page) {
        Column(Modifier.padding(horizontal = 8.dp).padding(bottom = 24.dp).verticalScroll(rememberScrollState())) {
            CountTitle("Subtasks", rows.size, Modifier.padding(start = 12.dp, bottom = 8.dp))
            for (k in rows) SubtaskRow(k) { all = false; open(k) }
        }
    }
}

@Composable
private fun SubtaskRow(key: SessionKey, onClick: () -> Unit) {
    val store = LocalStore.current
    val item = store.items[key] ?: return
    val asking = store.isAsking(key)
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Dray.Radius.md)).clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // The orb holds the face's place while it works, the asterisk otherwise.
        Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
            when {
                item.busy && !asking -> Orb(OrbKind.Working, 24.dp, label = "Working")
                store.inBackground(key) && !asking -> Orb(OrbKind.Background, 24.dp, label = "Background tasks running")
                else -> SubtaskIcon(20.dp)
            }
        }
        Text(
            item.title.ifEmpty { "Untitled" }, Modifier.weight(1f),
            style = Dray.Font.subhead.copy(color = if (asking) Dray.accent else Dray.text), maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}
