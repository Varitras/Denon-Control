package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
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

/** Enough for the names of a dozen speakers in large type. */
private const val VALUE_LINES = 12

/** The room between columns is part of each, so that they stand in line with one value and with two. */
private val BeforeNext = Modifier.padding(end = Spacing.gap)

/** From this text size on names have a line of their own, not beside something else. */
internal const val STACKED_FROM = 1.5f

/** All the [rows], as high as they need; what arrives stands beside what leaves. Without any it says [ifEmpty]. */
@Composable
fun Table(title: String, rows: List<ValueRow>, modifier: Modifier = Modifier, ifEmpty: String? = null) = Column(
    modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .padding(Spacing.tile, 12.dp)
) {
    val colours = MaterialTheme.colorScheme
    val hasOutputs = rows.any { it.output != null }
    val isStacked = LocalDensity.current.fontScale >= STACKED_FROM
    val heading = @Composable { modifier: Modifier ->
        FittingText(title, MaterialTheme.typography.titleMedium, modifier.asHeading(), maxLines = 2)
    }
    if (hasOutputs) {
        NameAndValues(isStacked, Modifier.padding(bottom = 4.dp), heading) {
            val side = Modifier.weight(1f).then(BeforeNext).unspoken()
            FittingText(stringResource(R.string.signal_in), TileType.name, side, colours.onSurfaceVariant)
            FittingText(stringResource(R.string.signal_out), TileType.name, side, colours.onSurfaceVariant)
        }
    } else {
        heading(Modifier.padding(bottom = 4.dp))
    }
    if (rows.isEmpty() && ifEmpty != null) FittingText(ifEmpty, TileType.table, maxLines = 2)
    rows.forEachIndexed { index, row ->
        if (index > 0) HorizontalDivider(color = colours.outlineVariant.copy(alpha = DIVIDER_ALPHA))
        TableRow(row, isStacked)
    }
}

/** The name in the first of three columns, or above the other two. */
@Composable
private fun NameAndValues(
    isStacked: Boolean,
    modifier: Modifier,
    name: @Composable (Modifier) -> Unit,
    values: @Composable RowScope.() -> Unit
) {
    if (isStacked) {
        return Column(modifier) {
            name(Modifier)
            Row(verticalAlignment = Alignment.CenterVertically, content = values)
        }
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        name(Modifier.weight(1f).then(BeforeNext))
        Row(Modifier.weight(2f), verticalAlignment = Alignment.CenterVertically, content = values)
    }
}

@Composable
private fun TableRow(row: ValueRow, isStacked: Boolean) {
    val colours = MaterialTheme.colorScheme
    NameAndValues(
        isStacked,
        Modifier
            .fillMaxWidth()
            .heightIn(min = ROW_HEIGHT)
            .semantics(mergeDescendants = true) {}
            .padding(vertical = 4.dp),
        name = { FittingText(row.name, TileType.name, it, colours.onSurfaceVariant, maxLines = 2) }
    ) {
        val value = Modifier.weight(1f).then(BeforeNext)
        FittingText(listOf(row.value), TileType.table, value, maxLines = VALUE_LINES, spoken = spokenValue(row))
        row.output?.let {
            val colour = if (row.isConverted) colours.tertiary else colours.onSurface
            FittingText(it, TileType.table, value.unspoken(), colour, VALUE_LINES)
        }
    }
}
