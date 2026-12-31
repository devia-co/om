package co.devia.om

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import co.devia.om.core.Diagram
import co.devia.om.core.Link
import co.devia.om.core.Shape
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin

// Always dark ink on white paper, like the picture it came from, whatever
// the phone's colours: the fills a reader reports were chosen for a white
// page.
private val Paper = Color.White
private val Ink = Color(0xFF1F2429)

/**
 * A diagram drawn again from what a reader saw in a picture: every shape,
 * line and word where it was in the picture, scaled to the screen's width.
 * How tall letters are comes from the core, so that words fit where they
 * were.
 */
@Composable
fun DiagramView(diagram: Diagram, modifier: Modifier = Modifier) {
    val measurer = rememberTextMeasurer()
    val wide = diagram.width.coerceAtLeast(1f)
    val high = diagram.height.coerceAtLeast(1f)
    Canvas(modifier.fillMaxWidth().aspectRatio(wide / high)) {
        val scale = size.width / wide
        drawRect(Paper)
        // Lines are drawn to the drawing's size too, and never hair-thin.
        val usual = diagram.textSize * scale
        val pen = Stroke(width = (usual / 9f).coerceAtLeast(1f))
        val dashes = PathEffect.dashPathEffect(floatArrayOf(pen.width * 4f, pen.width * 3f))
        diagram.shapes.forEach { shape(it, scale, pen, dashes, measurer) }
        diagram.links.forEach { link(it, scale, usual, pen, dashes, measurer) }
        diagram.texts.forEach { label ->
            line(
                label.text,
                Offset(label.at.x * scale, label.at.y * scale),
                measurer,
                letters(label.size * scale, colour(label.colour) ?: Ink),
            )
        }
    }
}

/** A colour the core gives as `0xRRGGBB`, or nothing when there is none. */
private fun colour(given: UInt?): Color? = given?.let { Color(0xFF000000 or it.toLong()) }

/** Letters `tall` pixels high. */
private fun DrawScope.letters(tall: Float, colour: Color, weight: FontWeight = FontWeight.Normal) =
    TextStyle(color = colour, fontSize = tall.coerceAtLeast(1f).toSp(), fontWeight = weight)

private fun DrawScope.shape(shape: Shape, scale: Float, pen: Stroke, dashes: PathEffect, measurer: TextMeasurer) {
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
            val corner =
                if (shape.outline == "cylinder") {
                    minOf(box.width, box.height) / 3f
                } else {
                    minOf(minOf(box.width, box.height) / 6f, pen.width * 5f)
                }
            outline.addRoundRect(RoundRect(box, CornerRadius(corner, corner)))
        }
        else -> outline.addRect(box)
    }
    colour(shape.fill)?.let { drawPath(outline, it) }
    val stroke = if (shape.dashed) Stroke(pen.width, pathEffect = dashes) else pen
    drawPath(outline, colour(shape.stroke) ?: Ink, style = stroke)
    val tall = shape.textSize * scale
    val step = tall * 1.25f
    val ink = if (shape.lightWords) Paper else Ink
    // A group's words are a title at its top left, out of the way of what it
    // holds; a box's are centred in it. Where there are several lines the
    // first is the name, and is heavier.
    shape.lines.forEachIndexed { index, words ->
        val heavy = shape.group || (index == 0 && shape.lines.size > 1)
        val own = if (shape.lightWords) Paper else colour(shape.lineColours.getOrNull(index)) ?: ink
        val style = letters(tall, own, if (heavy) FontWeight.SemiBold else FontWeight.Normal)
        if (shape.group) {
            val measured = measurer.measure(words, style, softWrap = false)
            drawText(measured, topLeft = Offset(box.left + tall * 0.6f, box.top + tall * 0.4f + index * step))
        } else {
            val down = (index - (shape.lines.size - 1) / 2f) * step
            line(words, Offset(box.center.x, box.center.y + down), measurer, style)
        }
    }
}

private fun DrawScope.link(
    link: Link,
    scale: Float,
    usual: Float,
    pen: Stroke,
    dashes: PathEffect,
    measurer: TextMeasurer,
) {
    val route = link.route.map { Offset(it.x * scale, it.y * scale) }
    if (route.size < 2) return
    val colour = colour(link.stroke) ?: Ink
    val path = Path().apply {
        moveTo(route.first().x, route.first().y)
        route.drop(1).forEach { lineTo(it.x, it.y) }
    }
    drawPath(path, colour, style = if (link.dashed) Stroke(pen.width, pathEffect = dashes) else pen)
    val long = usual * 0.9f
    if (link.arrow == "end" || link.arrow == "both") head(route[route.size - 2], route.last(), long, colour)
    if (link.arrow == "start" || link.arrow == "both") head(route[1], route.first(), long, colour)
    val text = link.text ?: return
    // Where the reader saw them, or failing that on the middle of the line.
    val middle = link.textAt?.let { Offset(it.x * scale, it.y * scale) }
        ?: route[(route.size - 1) / 2].let { from ->
            val to = route[(route.size - 1) / 2 + 1]
            Offset((from.x + to.x) / 2, (from.y + to.y) / 2)
        }
    val mark = colour(link.textFill)
    if (mark == null) {
        // Over a patch of paper so that the line does not cross them.
        val measured = measurer.measure(text, letters(usual, colour), softWrap = false)
        val corner = Offset(middle.x - measured.size.width / 2f, middle.y - measured.size.height / 2f)
        drawRect(Paper, corner, Size(measured.size.width.toFloat(), measured.size.height.toFloat()))
        drawText(measured, topLeft = corner)
        return
    }
    // On a mark of their own, as a numbered disc on an arrow is: a disc for
    // a letter or two, and a pill for more.
    val style = letters(usual, if (link.lightText) Paper else Ink, FontWeight.SemiBold)
    val measured = measurer.measure(text, style, softWrap = false)
    val high = usual * 1.9f
    val wide = maxOf(high, measured.size.width + usual)
    drawRoundRect(
        mark,
        topLeft = Offset(middle.x - wide / 2f, middle.y - high / 2f),
        size = Size(wide, high),
        cornerRadius = CornerRadius(high / 2f, high / 2f),
    )
    drawText(measured, topLeft = Offset(middle.x - measured.size.width / 2f, middle.y - measured.size.height / 2f))
}

/** An arrowhead at `tip`, pointing the way the line arrives from `before`. */
private fun DrawScope.head(before: Offset, tip: Offset, long: Float, colour: Color) {
    val angle = atan2(tip.y - before.y, tip.x - before.x)
    val spread = 0.45f
    val head = Path().apply {
        moveTo(tip.x, tip.y)
        lineTo(tip.x - long * cos(angle - spread), tip.y - long * sin(angle - spread))
        lineTo(tip.x - long * cos(angle + spread), tip.y - long * sin(angle + spread))
        close()
    }
    drawPath(head, colour)
}

/** One line of words centred on `middle`. */
private fun DrawScope.line(words: String, middle: Offset, measurer: TextMeasurer, style: TextStyle) {
    val measured = measurer.measure(words, style, softWrap = false)
    drawText(measured, topLeft = Offset(middle.x - measured.size.width / 2f, middle.y - measured.size.height / 2f))
}
