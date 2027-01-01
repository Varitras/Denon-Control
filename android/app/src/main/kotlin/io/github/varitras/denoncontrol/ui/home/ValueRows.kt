package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.ValueRow
import io.github.varitras.denoncontrol.ui.parts.largestFitting
import io.github.varitras.denoncontrol.ui.parts.readAs
import io.github.varitras.denoncontrol.ui.parts.rememberMeasurer
import io.github.varitras.denoncontrol.ui.parts.smallest
import io.github.varitras.denoncontrol.ui.parts.spokenValue
import io.github.varitras.denoncontrol.ui.parts.unspoken
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType

/** Any character does: the height of a line does not depend on it. */
private const val ANY_TEXT = "0"

/** One size for all rows, and as many of them, from the first, as have room in it. */
private class RowsLayout(val style: TextStyle, val count: Int)

/**
 * [fits] tells whether a row has room across. The size is the largest in which all the rows shown
 * do; a row that never does ends in dots and does not make the others small.
 */
private fun Density.layOut(
    measurer: TextMeasurer,
    rows: List<ValueRow>,
    nameStyle: TextStyle,
    style: TextStyle,
    height: Dp,
    apart: Dp,
    fits: (ValueRow, TextStyle) -> Boolean
): RowsLayout {
    fun rowsIn(size: TextStyle): Int {
        val line = listOf(size, nameStyle.sizedAs(size)).maxOf { measurer.measure(ANY_TEXT, it).size.height }
        return ((height.toPx() + apart.toPx()) / (line + apart.toPx())).toInt().coerceAtLeast(1)
    }
    val smallest = smallest(style)
    val regular = rows.filter { fits(it, smallest) }.toSet()
    val chosen = largestFitting(style) { size ->
        rows.take(rowsIn(size)).all { it !in regular || fits(it, size) }
    } ?: smallest
    return RowsLayout(chosen, rowsIn(chosen).coerceAtMost(rows.size))
}

private fun TextMeasurer.width(text: String, style: TextStyle) = measure(text, style, maxLines = 1).size.width

/** Names on the left, values on the right, as many as fit. The most important come first. */
@Composable
fun ValueRows(rows: List<ValueRow>, modifier: Modifier = Modifier) = BoxWithConstraints(modifier) {
    val measurer = rememberMeasurer()
    val density = LocalDensity.current
    val nameStyle = TileType.name
    val style = TileType.row
    val layout = remember(rows.map { it.name to it.value }, style, maxWidth, maxHeight, density) {
        density.layOut(measurer, rows, nameStyle, style, maxHeight, ROW_GAP) { row, size ->
            val names = measurer.width(row.name, nameStyle.sizedAs(size))
            val room = with(density) { (maxWidth - Spacing.gap).roundToPx() }
            names + measurer.width(row.value, size) <= room
        }
    }
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    // A row by itself stands where the first one always does.
    Column(Modifier.fillMaxSize(), if (layout.count == 1) Arrangement.Top else Arrangement.SpaceEvenly) {
        rows.take(layout.count).forEach { row ->
            Row(
                Modifier.fillMaxWidth(),
                Arrangement.spacedBy(Spacing.gap),
                Alignment.CenterVertically
            ) {
                Text(row.name, color = quiet, maxLines = 1, style = nameStyle.sizedAs(layout.style))
                Text(
                    row.value,
                    Modifier.weight(1f).readAs(row.value),
                    textAlign = TextAlign.End,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = layout.style
                )
            }
        }
    }
}

private val ROW_GAP = 1.dp
private val TABLE_GAP = 5.dp
private const val TABLE_COLUMNS = 3

/** What arrives beside what leaves; a value without a counterpart has the room of both. */
@Composable
fun ValueTable(title: String, rows: List<ValueRow>, modifier: Modifier = Modifier) = Column(modifier) {
    val colours = MaterialTheme.colorScheme
    val quiet = colours.onSurfaceVariant
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.gap)) {
        FittingText(title, MaterialTheme.typography.titleMedium, Modifier.weight(1f))
        FittingText(stringResource(R.string.signal_in), TileType.name, Modifier.weight(1f).unspoken(), quiet)
        FittingText(stringResource(R.string.signal_out), TileType.name, Modifier.weight(1f).unspoken(), quiet)
    }
    BoxWithConstraints(Modifier.weight(1f)) {
        val measurer = rememberMeasurer()
        val density = LocalDensity.current
        val nameStyle = TileType.name
        val style = TileType.table
        val column = (maxWidth - Spacing.gap * (TABLE_COLUMNS - 1)) / TABLE_COLUMNS
        val layout = remember(rows.map { Triple(it.name, it.value, it.output) }, style, maxWidth, maxHeight, density) {
            density.layOut(measurer, rows, nameStyle, style, maxHeight, TABLE_GAP) { row, size ->
                val one = with(density) { column.roundToPx() }
                val value = if (row.output == null) one * 2 else one
                measurer.width(row.name, nameStyle.sizedAs(size)) <= one &&
                    measurer.width(row.value, size) <= value &&
                    measurer.width(row.output.orEmpty(), size) <= one
            }
        }
        Column(Modifier.fillMaxSize()) {
            rows.take(layout.count).forEach { row ->
                HorizontalDivider(color = colours.outlineVariant.copy(alpha = DIVIDER_ALPHA))
                TableRow(row, column, nameStyle.sizedAs(layout.style), layout.style, Modifier.weight(1f))
            }
        }
    }
}

private const val DIVIDER_ALPHA = 0.5f

@Composable
private fun TableRow(row: ValueRow, column: Dp, nameStyle: TextStyle, style: TextStyle, modifier: Modifier) = Row(
    modifier.fillMaxWidth(),
    Arrangement.spacedBy(Spacing.gap),
    Alignment.CenterVertically
) {
    val colours = MaterialTheme.colorScheme
    Cell(row.name, nameStyle, colours.onSurfaceVariant, Modifier.width(column))
    if (row.output == null) {
        Cell(row.value, style, colours.onSurface, Modifier.weight(1f))
    } else {
        Cell(row.value, style, colours.onSurface, Modifier.width(column), spoken = spokenValue(row))
        val colour = if (row.isConverted) colours.tertiary else colours.onSurface
        Cell(row.output, style, colour, Modifier.width(column).unspoken())
    }
}

@Composable
private fun Cell(text: String, style: TextStyle, colour: Color, modifier: Modifier, spoken: String = text) =
    Text(text, modifier.readAs(text, spoken), colour, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style)

/** Names go along with the size of their values, but are never larger than usual. */
private fun TextStyle.sizedAs(value: TextStyle): TextStyle {
    val isSmaller = value.fontSize.value < fontSize.value
    return if (isSmaller) copy(fontSize = value.fontSize, lineHeight = value.lineHeight) else this
}
