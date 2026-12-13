package com.yogesh.dray.ui

import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// LineageRails.tsx (#2155), restated for the Tasks sheet's rows.

/**
 * Rail geometry, from the row's left edge: a task's subtasks hang off a rail dropped from the centre
 * of its 22dp face, past the row's 12dp padding. A subtask's orb lands on the rail its own subtasks
 * hang from, so `step` is `elbow` plus half the face.
 */
internal object Rails {
    val x = 23.dp
    val elbow = 13.dp
    val step = 24.dp
}

/**
 * A nested row's lineage, drawn behind it as rails: the row elbows onto its parent's, and an
 * ancestor's carries straight through to the last row of its subtree. `guides` holds, per level
 * above, whether that ancestor's line carries on below; the last is the parent's. `opens` starts this
 * row's own rail for the rows under it, `clear` below its centre so it misses the face. Rows must sit
 * flush, or a rail that carries on reads dashed. Opaque, so a joint draws no brighter than the rail.
 */
fun Modifier.lineageRails(
    depth: Int, guides: List<Boolean>, opens: Boolean, mid: Dp, clear: Dp,
    railX: Dp = Rails.x, step: Dp = Rails.step, elbow: Dp = Rails.elbow,
): Modifier = if (depth == 0 && !opens) this else drawBehind {
    val w = 1.dp.toPx()
    val x0 = railX.toPx()
    val s = step.toPx()
    val m = mid.toPx()
    fun line(from: Offset, to: Offset) = drawLine(Dray.connector, from, to, w)
    for (level in 0 until (depth - 1).coerceAtLeast(0)) if (guides.getOrElse(level) { false }) {
        line(Offset(x0 + level * s, 0f), Offset(x0 + level * s, size.height))
    }
    if (depth > 0) {
        val own = x0 + (depth - 1) * s
        // Stops at the elbow unless the parent's rail carries on below: never a full-height line with the corner over half of it.
        val carries = guides.getOrElse(depth - 1) { false }
        line(Offset(own, 0f), Offset(own, if (carries) size.height else m + w / 2))
        line(Offset(own, m), Offset(own + elbow.toPx() - 5.dp.toPx(), m))
    }
    if (opens) {
        val x = x0 + depth * s
        line(Offset(x, m + clear.toPx()), Offset(x, size.height))
    }
}
