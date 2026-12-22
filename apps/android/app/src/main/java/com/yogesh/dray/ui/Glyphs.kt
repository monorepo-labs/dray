package com.yogesh.dray.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.yogesh.dray.wire.PrMark
import java.util.concurrent.ConcurrentHashMap

/** A branch's pull request glyph, the desktop's `PrStateIcon`: Lucide's shapes in GitHub's colours, red while checks fail. */
@Composable
fun PrGlyph(mark: PrMark, size: Dp = 15.dp) {
    val merged = mark.state == "MERGED"
    val failing = !merged && mark.checksState == "FAILING"
    val tone = when {
        failing -> Dray.destructive
        merged -> Dray.merged
        mark.isDraft -> Dray.secondary
        else -> Dray.add
    }
    val state = if (merged) "merged" else if (mark.isDraft) "draft" else "open"
    Canvas(Modifier.size(size).semantics { contentDescription = "Pull request #${mark.number}, $state${if (failing) ", checks failing" else ""}" }) {
        val p = Path().apply {
            addOval(Rect(15f, 15f, 21f, 21f))
            addOval(Rect(3f, 3f, 9f, 9f))
            when {
                merged -> {
                    moveTo(6f, 21f); lineTo(6f, 9f)
                    arcTo(Rect(6f, 0f, 24f, 18f), 180f, -90f, false)
                }
                mark.isDraft -> {
                    moveTo(6f, 9f); lineTo(6f, 21f)
                    moveTo(18f, 6f); lineTo(18f, 5f)
                    moveTo(18f, 11f); lineTo(18f, 10f)
                }
                else -> {
                    moveTo(6f, 9f); lineTo(6f, 21f)
                    moveTo(13f, 6f); lineTo(16f, 6f)
                    arcTo(Rect(14f, 6f, 18f, 10f), 270f, 90f, false)
                    lineTo(18f, 15f)
                }
            }
        }
        scale(this.size.width / 24f, pivot = Offset.Zero) {
            drawPath(p, tone, style = Stroke(1.5f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

private class Svg(val box: List<Float>, val paths: List<Pair<Path, Float>>)

private val svgs = ConcurrentHashMap<String, Svg>()

/**
 * An agent's mark, read from the same SVG the iOS app ships, drawn in one ink. A path's own `opacity`
 * thins that ink. An agent added on the server (`acp:<id>`) ships none and draws a sparkle, as on iOS.
 */
@Composable
fun AgentMark(harness: String, size: Dp = 13.dp, tint: Color = Dray.text) {
    val context = LocalContext.current
    val svg = remember(harness) {
        svgs[harness] ?: runCatching {
            val text = context.assets.open("agents/$harness.svg").bufferedReader().readText()
            val box = Regex("""viewBox="([\d.\s-]+)"""").find(text)?.groupValues?.get(1)?.trim()?.split(Regex("\\s+"))?.map { it.toFloat() }
            val evenOdd = text.contains("evenodd")
            val paths = Regex("""<path[^>]*>""").findAll(text).mapNotNull { tag ->
                val d = Regex("""\sd="([^"]+)"""").find(tag.value)?.groupValues?.get(1) ?: return@mapNotNull null
                val opacity = Regex("""\sopacity="([\d.]+)"""").find(tag.value)?.groupValues?.get(1)?.toFloatOrNull() ?: 1f
                PathParser().parsePathString(d).toPath().apply { if (evenOdd) fillType = PathFillType.EvenOdd } to opacity
            }.toList()
            Svg(box?.takeIf { it.size == 4 } ?: listOf(0f, 0f, 24f, 24f), paths).also { svgs[harness] = it }
        }.getOrNull()
    } ?: return Icon(Icons.Filled.AutoAwesome, null, Modifier.size(size), tint = tint)
    Canvas(Modifier.size(size)) {
        val (x, y, w, h) = svg.box
        val s = minOf(this.size.width / w, this.size.height / h)
        scale(s, pivot = Offset.Zero) {
            translate(-x, -y) { svg.paths.forEach { (path, opacity) -> drawPath(path, tint, alpha = opacity) } }
        }
    }
}

/** The disclosure chevron: turned down when open, brighter too. */
@Composable
fun Chevron(open: Boolean, modifier: Modifier = Modifier) {
    val angle by animateFloatAsState(if (open) 90f else 0f, label = "chevron")
    Icon(
        Icons.AutoMirrored.Filled.KeyboardArrowRight, null,
        modifier.size(16.dp).rotate(angle),
        tint = if (open) Dray.secondary else Dray.tertiary,
    )
}
