package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType

/** A name with its value; [output] only where a second column has something to say. */
class ValueRow(val name: String, val value: String, val output: String? = null, val isConverted: Boolean = false)

/** Which side a value belongs to is only seen, so it is said where the two differ. */
@Composable
internal fun spokenValue(row: ValueRow): String = if (row.output == null || row.output == row.value) {
    row.value
} else {
    stringResource(R.string.value_converted_spoken, spoken(row.value), spoken(row.output))
}

@Composable
private fun spoken(value: String): String =
    if (value == stringResource(R.string.value_unknown)) stringResource(R.string.value_unknown_spoken) else value

/** For what the words beside it say already. */
internal fun Modifier.unspoken(): Modifier = semantics(mergeDescendants = true) { hideFromAccessibility() }

private val ROW_HEIGHT = 38.dp
private const val DIVIDER_ALPHA = 0.5f
private const val VALUE_LINES = 3

/** The room between columns is part of each, so that they stand in line with one value and with two. */
private val BeforeNext = Modifier.padding(end = Spacing.gap)

/** All the [rows], as high as they need; what arrives stands beside what leaves. */
@Composable
fun Table(title: String, rows: List<ValueRow>, modifier: Modifier = Modifier) = Column(
    modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .padding(Spacing.tile, 12.dp)
) {
    val colours = MaterialTheme.colorScheme
    val hasOutputs = rows.any { it.output != null }
    Row(Modifier.padding(bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        FittingText(title, MaterialTheme.typography.titleMedium, Modifier.weight(1f).then(BeforeNext).asHeading())
        if (hasOutputs) {
            val quiet = colours.onSurfaceVariant
            val side = Modifier.weight(1f).then(BeforeNext).unspoken()
            FittingText(stringResource(R.string.signal_in), TileType.name, side, quiet)
            FittingText(stringResource(R.string.signal_out), TileType.name, side, quiet)
        }
    }
    rows.forEachIndexed { index, row ->
        if (index > 0) HorizontalDivider(color = colours.outlineVariant.copy(alpha = DIVIDER_ALPHA))
        TableRow(row)
    }
}

@Composable
private fun TableRow(row: ValueRow) = Row(
    Modifier
        .fillMaxWidth()
        .heightIn(min = ROW_HEIGHT)
        .semantics(mergeDescendants = true) {}
        .padding(vertical = 4.dp),
    verticalAlignment = Alignment.CenterVertically
) {
    val colours = MaterialTheme.colorScheme
    val style = TileType.table
    FittingText(row.name, TileType.name, Modifier.weight(1f).then(BeforeNext), colours.onSurfaceVariant, maxLines = 2)
    val values = if (row.output == null) 2f else 1f
    FittingText(
        listOf(row.value),
        style,
        Modifier.weight(values).then(BeforeNext),
        maxLines = VALUE_LINES,
        spoken = spokenValue(row)
    )
    row.output?.let {
        val colour = if (row.isConverted) colours.tertiary else colours.onSurface
        FittingText(it, style, Modifier.weight(1f).then(BeforeNext).unspoken(), colour, VALUE_LINES)
    }
}
