package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import io.github.varitras.denoncontrol.R

/** Whatever text size the phone is set to, nothing gets smaller than small print. */
private val SMALLEST_TEXT = 11.dp
private val TEXT_STEP = 1.dp

/** Down to this part of the size asked for, a full text is better than a shorter one. */
private const val COMFORTABLE = 0.7f
private const val MEASURED_TEXTS = 64

private fun TextStyle.withSize(pixels: Float, density: Density) = with(density) {
    val lineHeight = lineHeight.toPx() / fontSize.toPx()
    copy(fontSize = pixels.toSp(), lineHeight = lineHeight.em)
}

/** The style in its own size and in smaller ones, down to [least] pixels. */
private fun TextStyle.sizes(density: Density, least: Float): Sequence<TextStyle> {
    val largest = with(density) { fontSize.toPx() }
    val step = with(density) { TEXT_STEP.toPx() }
    return generateSequence(largest) { it - step }
        .takeWhile { it == largest || it >= least }
        .map { withSize(it, density) }
}

/** The first of the sizes from that of [style] down to small print that [fits]; `null` if none does. */
internal fun Density.largestFitting(style: TextStyle, fits: (TextStyle) -> Boolean): TextStyle? =
    style.sizes(this, least = SMALLEST_TEXT.toPx()).firstOrNull(fits)

internal fun Density.smallest(style: TextStyle): TextStyle = style.sizes(this, SMALLEST_TEXT.toPx()).last()

@Composable
internal fun rememberMeasurer() = rememberTextMeasurer(MEASURED_TEXTS)

/** They stay beside their number. */
private val UNITS = setOf("kHz", "Bit", "bit", "dB", "min")

/** Where a word may go on in the next line, as in `CBL/SAT`. */
private const val JOINTS = "-/"

private class FittedText(val text: String, val style: TextStyle)

private fun TextLayoutResult.isWhole(space: Constraints): Boolean {
    val text = layoutInput.text
    val lineStarts = (1 until lineCount).map(::getLineStart)
    // A word wider than the line is broken in the middle.
    val breaksWord = lineStarts.any { start -> !text[start - 1].isWhitespace() && text[start - 1] !in JOINTS }
    val leavesNumber = lineStarts.any { start -> text.substring(start).substringBefore(' ') in UNITS }
    return !hasVisualOverflow && size.height <= space.maxHeight && !breaksWord && !leavesNumber
}

/** In how many lines of which room a text has to fit. */
internal class TextRoom(val space: Constraints, val maxLines: Int, val density: Density)

private fun TextMeasurer.fitting(text: String, style: TextStyle, room: TextRoom, least: Float): TextStyle? =
    style.sizes(room.density, least).firstOrNull { size ->
        val width = Constraints(maxWidth = room.space.maxWidth)
        measure(text, size, TextOverflow.Clip, room.maxLines > 1, room.maxLines, width).isWhole(room.space)
    }

private fun Density.comfortable(style: TextStyle) = maxOf(SMALLEST_TEXT.toPx(), style.fontSize.toPx() * COMFORTABLE)

/** Whether [text] can be read in this room in much the size it asks for. */
internal fun TextMeasurer.fitsWell(text: String, style: TextStyle, room: TextRoom): Boolean =
    fitting(text, style, room, room.density.comfortable(style)) != null

private fun TextMeasurer.fit(texts: List<String>, style: TextStyle, room: TextRoom): FittedText {
    val density = room.density
    val sizes = listOf(density.comfortable(style), with(density) { SMALLEST_TEXT.toPx() })
    val fitting = sizes.firstNotNullOfOrNull { least ->
        texts.firstNotNullOfOrNull { text -> fitting(text, style, room, least)?.let { FittedText(text, it) } }
    }
    return fitting ?: FittedText(texts.last(), density.smallest(style))
}

/** For a text with a box of its own around it, as [FittingText] has: the heading is what it says. */
fun Modifier.asHeading() = semantics(mergeDescendants = true) { heading() }

/** Has a screen reader say [spoken] in place of [shown], and never a mere dash. */
@Composable
fun Modifier.readAs(shown: String, spoken: String = shown): Modifier {
    val isUnknown = spoken == stringResource(R.string.value_unknown)
    val words = if (isUnknown) stringResource(R.string.value_unknown_spoken) else spoken
    return if (words == shown) this else semantics { contentDescription = words }
}

/**
 * Shows the first of [texts] that fits, the longest comes first. It gets smaller before a shorter one
 * takes its place. Only when not even the last one fits in small print does it end in dots; a screen
 * reader always reads [spoken].
 */
@Composable
fun FittingText(
    texts: List<String>,
    style: TextStyle,
    modifier: Modifier = Modifier,
    colour: Color = Color.Unspecified,
    maxLines: Int = 1,
    textAlign: TextAlign? = null,
    spoken: String = texts.first()
) = BoxWithConstraints(modifier, propagateMinConstraints = true) {
    val measurer = rememberMeasurer()
    val density = LocalDensity.current
    val fitted = remember(measurer, texts, style, constraints, maxLines, density) {
        measurer.fit(texts, style, TextRoom(constraints, maxLines, density))
    }
    Text(
        fitted.text,
        Modifier.readAs(fitted.text, spoken),
        style = fitted.style,
        color = colour,
        textAlign = textAlign,
        maxLines = maxLines,
        softWrap = maxLines > 1,
        overflow = TextOverflow.Ellipsis
    )
}

@Composable
fun FittingText(
    text: String,
    style: TextStyle,
    modifier: Modifier = Modifier,
    colour: Color = Color.Unspecified,
    maxLines: Int = 1,
    textAlign: TextAlign? = null
) = FittingText(listOf(text), style, modifier, colour, maxLines, textAlign)
