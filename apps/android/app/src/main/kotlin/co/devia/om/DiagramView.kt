package co.devia.om

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.sp
import co.devia.om.core.Diagram
import co.devia.om.core.Link
import co.devia.om.core.Shape
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

/**
 * A diagram drawn again from what a reader saw in a picture: every shape,
 * line and word where it was in the picture, scaled to the screen's width.
 */
@Composable
fun DiagramView(diagram: Diagram, modifier: Modifier = Modifier) {
    val ink = MaterialTheme.colorScheme.onSurface
    val paper = MaterialTheme.colorScheme.surface
    val measurer = rememberTextMeasurer()
    val wide = diagram.width.coerceAtLeast(1f)
    val high = diagram.height.coerceAtLeast(1f)
    Canvas(modifier.fillMaxWidth().aspectRatio(wide / high)) {
        val scale = size.width / wide
        // Words are sized to the drawing, not to the screen: a line of text
        // is about a fiftieth of the drawing's height, and never unreadable.
        val letters = TextStyle(color = ink, fontSize = (high * scale / 50f).coerceAtLeast(7f).toSp())
        val pen = Stroke(width = (1.5f * density))
        val dashes = PathEffect.dashPathEffect(floatArrayOf(6f * density, 4f * density))
        diagram.shapes.forEach { shape(it, scale, ink, paper, pen, dashes, measurer, letters) }
        diagram.links.forEach { link(it, scale, ink, paper, pen, dashes, measurer, letters) }
        diagram.texts.forEach { label ->
            words(
                listOf(label.text),
                Offset(label.at.x * scale, label.at.y * scale),
                measurer,
                letters.copy(color = colour(label.colour) ?: ink),
            )
        }
    }
}

/** A colour written as `#rrggbb`, or nothing when it is absent or is not one. */
internal fun colour(written: String?): Color? {
    val digits = written?.removePrefix("#")?.takeIf { it.length == 6 } ?: return null
    return digits.toLongOrNull(16)?.let { Color(0xFF000000 or it) }
}

private fun DrawScope.shape(
    shape: Shape,
    scale: Float,
    ink: Color,
    paper: Color,
    pen: Stroke,
    dashes: PathEffect,
    measurer: TextMeasurer,
    letters: TextStyle,
) {
    val box = Rect(shape.left * scale, shape.top * scale, shape.right * scale, shape.bottom * scale)
    val outline = Path()
    when (shape.outline) {
        "ellipse" -> outline.addOval(box)
        "diamond" -> {
            outline.moveTo(box.center.x, box.top)
            outline.lineTo(box.right, box.center.y)
            outline.lineTo(box.center.x, box.bottom)
            outline.lineTo(box.left, box.center.y)
            outline.close()
        }
        "rounded", "cylinder" -> {
            val corner = minOf(box.width, box.height) / if (shape.outline == "cylinder") 3f else 6f
            outline.addRoundRect(
                androidx.compose.ui.geometry.RoundRect(box, CornerRadius(corner, corner)),
            )
        }
        else -> outline.addRect(box)
    }
    colour(shape.fill)?.let { drawPath(outline, it) }
    val line = if (shape.dashed) Stroke(pen.width, pathEffect = dashes) else pen
    drawPath(outline, colour(shape.stroke) ?: ink, style = line)
    if (shape.lines.isEmpty()) return
    // A group's words sit at its top left, out of the way of what it holds.
    if (shape.group) {
        val measured = measurer.measure(shape.lines.joinToString("\n"), letters)
        val corner = Offset(box.left + 4f * density, box.top + 2f * density)
        drawRect(paper, corner, Size(measured.size.width.toFloat(), measured.size.height.toFloat()))
        drawText(measured, topLeft = corner)
    } else {
        words(shape.lines, box.center, measurer, letters)
    }
}

private fun DrawScope.link(
    link: Link,
    scale: Float,
    ink: Color,
    paper: Color,
    pen: Stroke,
    dashes: PathEffect,
    measurer: TextMeasurer,
    letters: TextStyle,
) {
    val route = link.route.map { Offset(it.x * scale, it.y * scale) }
    if (route.size < 2) return
    val colour = colour(link.stroke) ?: ink
    val path = Path().apply {
        moveTo(route.first().x, route.first().y)
        route.drop(1).forEach { lineTo(it.x, it.y) }
    }
    drawPath(path, colour, style = if (link.dashed) Stroke(pen.width, pathEffect = dashes) else pen)
    if (link.arrow == "end" || link.arrow == "both") head(route[route.size - 2], route.last(), colour)
    if (link.arrow == "start" || link.arrow == "both") head(route[1], route.first(), colour)
    link.text?.let { text ->
        // On the middle of the line, over a patch of paper so it can be read.
        val middle = route[(route.size - 1) / 2].let { from ->
            val to = route[(route.size - 1) / 2 + 1]
            Offset((from.x + to.x) / 2, (from.y + to.y) / 2)
        }
        val measured = measurer.measure(text, letters.copy(color = colour))
        val corner = Offset(middle.x - measured.size.width / 2f, middle.y - measured.size.height / 2f)
        drawRect(paper, corner, Size(measured.size.width.toFloat(), measured.size.height.toFloat()))
        drawText(measured, topLeft = corner)
    }
}

/** An arrowhead at `tip`, pointing the way the line arrives from `before`. */
private fun DrawScope.head(before: Offset, tip: Offset, colour: Color) {
    val angle = atan2(tip.y - before.y, tip.x - before.x)
    val long = 9f * density
    val spread = 0.45f
    val head = Path().apply {
        moveTo(tip.x, tip.y)
        lineTo(tip.x - long * cos(angle - spread), tip.y - long * sin(angle - spread))
        lineTo(tip.x - long * cos(angle + spread), tip.y - long * sin(angle + spread))
        close()
    }
    drawPath(head, colour)
}

/** Lines of words centred on `middle`. */
private fun DrawScope.words(lines: List<String>, middle: Offset, measurer: TextMeasurer, letters: TextStyle) {
    val measured = measurer.measure(lines.joinToString("\n"), letters.copy(textAlign = androidx.compose.ui.text.style.TextAlign.Center))
    drawText(measured, topLeft = Offset(middle.x - measured.size.width / 2f, middle.y - measured.size.height / 2f))
}
