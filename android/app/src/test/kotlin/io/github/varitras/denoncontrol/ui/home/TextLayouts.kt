package io.github.varitras.denoncontrol.ui.home

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.TextLayoutResult

/** Pixels lost to rounding. */
private const val ROUNDING = 1.5f

private class ShownText(val layout: TextLayoutResult, val place: Rect) {
    val text get() = layout.layoutInput.text.text
}

private fun SemanticsNode.all(): List<SemanticsNode> = listOf(this) + children.flatMap { it.all() }

private val SemanticsNode.place get() = Rect(positionInRoot, Size(size.width.toFloat(), size.height.toFloat()))

private fun SemanticsNode.shownTexts(): List<ShownText> = all().mapNotNull { node ->
    val results = mutableListOf<TextLayoutResult>()
    val isLaidOut = node.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(results) == true
    if (isLaidOut) ShownText(results.first(), node.place) else null
}

/**
 * What of the text on this tile cannot be read. The node has to be of the unmerged tree.
 * [mayEndInDots]: for names of any length, where dots at the end are the last resort.
 */
fun SemanticsNode.textProblems(mayEndInDots: Boolean = false): List<String> {
    val texts = shownTexts()
    return texts.flatMap { it.problems(within = place, mayEndInDots) } + texts.overlaps()
}

private fun ShownText.problems(within: Rect, mayEndInDots: Boolean): List<String> {
    val lines = 0 until layout.lineCount
    val hasDots = lines.any(layout::isLineEllipsized)
    val widest = lines.maxOf { layout.getLineRight(it) - layout.getLineLeft(it) }
    val isCut = layout.multiParagraph.height > layout.size.height + ROUNDING ||
        widest > layout.size.width + ROUNDING || (layout.multiParagraph.didExceedMaxLines && !hasDots)
    val breaksWord = lines.toList().dropLast(1).any { line ->
        val end = layout.getLineEnd(line)
        !text[end - 1].isWhitespace() && text[end - 1] !in "-/" && !text[end].isWhitespace()
    }
    val leavesNumber = lines.drop(1).any { text.substring(layout.getLineStart(it)) in setOf("kHz", "Bit", "bit") }
    val isOutside = place.left < within.left - ROUNDING || place.top < within.top - ROUNDING ||
        place.right > within.right + ROUNDING || place.bottom > within.bottom + ROUNDING
    return listOfNotNull(
        "“$text” is cut off".takeIf { isCut },
        "“$text” ends in dots".takeIf { hasDots && !mayEndInDots },
        "“$text” breaks in a word".takeIf { breaksWord && !hasDots },
        "“$text” parts number and unit".takeIf { leavesNumber },
        "“$text” leaves its tile: $place in $within".takeIf { isOutside }
    )
}

private fun List<ShownText>.overlaps(): List<String> = flatMapIndexed { index, one ->
    drop(index + 1).filter { other ->
        // A field to write in has a text also while it is empty.
        if (one.text.isEmpty() || other.text.isEmpty()) return@filter false
        // The volume is written once in each of its two colours.
        if (one.text == other.text && one.place == other.place) return@filter false
        val shared = one.place.intersect(other.place)
        shared.width > ROUNDING && shared.height > ROUNDING
    }.map { "“${one.text}” lies over “${it.text}”" }
}

/** All that can be read on the tile. */
fun SemanticsNode.words(): List<String> = all().flatMap { node ->
    node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }
}
