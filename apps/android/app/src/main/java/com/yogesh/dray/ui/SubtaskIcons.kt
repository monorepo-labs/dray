package com.yogesh.dray.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.cos
import kotlin.math.sin

// SubtaskIcons.tsx (#2005), restated: the six-point asterisk a task spins while its hidden subtasks work.

/** Six arms from the centre of a 16-unit box, the first pointing up, clockwise; `from` leaves the spinner's hole. */
private fun DrawScope.arms(from: Float, tint: Color, alpha: (Int) -> Float) {
    val u = size.minDimension / 16f
    for (i in 0 until 6) {
        val a = Math.toRadians(-90.0 + i * 60).toFloat()
        fun p(r: Float) = Offset((8 + r * cos(a)) * u, (8 + r * sin(a)) * u)
        drawLine(tint, p(from), p(6f), 1.25f * u, StrokeCap.Round, alpha = alpha(i))
    }
}

/**
 * On a task while any of its subtasks work: the mark as a spinner, one bright arm with the rest fading
 * behind it, turned a sixth at a time. Nothing while they sit idle. The turn is read in the layer alone,
 * so a step redraws this glyph and never recomposes the row.
 */
@Composable
fun SubtaskSpinner(size: Dp = 16.dp) {
    val step = remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) { while (true) { delay(150); step.intValue = (step.intValue + 1) % 6 } }
    Canvas(Modifier.size(size).semantics { contentDescription = "Subtasks working" }.graphicsLayer { rotationZ = step.intValue * 60f }) {
        // The arm before the lit one trails brightest, so the turn reads clockwise.
        arms(1.5f, Dray.text) { i -> maxOf(0.2f, 1f - ((6 - i) % 6) / 6f) }
    }
}
