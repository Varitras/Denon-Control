package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.GridCellView
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.asHeading
import io.github.varitras.denoncontrol.ui.parts.readingText
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.parts.unspoken
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType

/** As wide are both grids of the receiver's info screen. */
private const val COLUMNS = 5
private val CELL_HEIGHT = 36.dp
private val CELL_GAP = 6.dp

/** On a wide page the grid keeps the look of the receiver's. */
private val WIDEST_GRID = 420.dp

@Composable
internal fun ArrivingChannels(signal: SignalView) =
    ChannelGrid(stringResource(R.string.input_signal), signal.channelsIn, signal.arriving)

@Composable
internal fun ActiveSpeakers(view: ReceiverView) {
    val headphones = when (view.headphones) {
        Headphones.BLUETOOTH -> stringResource(R.string.headphones_bluetooth)
        Headphones.PLUGGED_IN -> stringResource(R.string.headphones_plugged_in)
        Headphones.NONE -> null
    }
    ChannelGrid(stringResource(R.string.active_speakers), view.signal.channelsOut, view.signal.speakers, headphones)
}

/** What is active is filled, everything else only has an edge; [note] is said above the cells. */
@Composable
private fun ChannelGrid(title: String, count: Reading, cells: List<GridCellView>, note: String? = null) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .padding(Spacing.tile, 12.dp),
    Arrangement.spacedBy(Spacing.gap)
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.gap), Alignment.CenterVertically) {
        FittingText(
            title,
            MaterialTheme.typography.titleMedium,
            Modifier.weight(2f).then(Modifier.asHeading()),
            maxLines = 2
        )
        FittingText(readingText(count), TileType.table, Modifier.weight(1f), maxLines = 2, textAlign = TextAlign.End)
    }
    note?.let { FittingText(it, TileType.name, colour = quiet, maxLines = 2) }
    if (cells.isNotEmpty()) Cells(cells)
}

@Composable
private fun Cells(cells: List<GridCellView>) {
    val active = cells.filter { it.isActive }.map { speakerName(it.label) }
    val spoken = if (active.isEmpty()) {
        stringResource(R.string.channels_none_active)
    } else {
        stringResource(R.string.channels_active, active.joinToString())
    }
    val places = cells.associateBy { it.row.toInt() to it.column.toInt() }
    // One stop for a screen reader, not two dozen.
    val grid = Modifier.widthIn(max = WIDEST_GRID).semantics(mergeDescendants = true) { contentDescription = spoken }
    Column(grid, Arrangement.spacedBy(CELL_GAP)) {
        for (row in 0..cells.maxOf { it.row.toInt() }) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(CELL_GAP)) {
                repeat(COLUMNS) { column ->
                    val place = Modifier.weight(1f)
                    places[row to column]?.let { Cell(it, place) } ?: Spacer(place)
                }
            }
        }
    }
}

@Composable
private fun Cell(cell: GridCellView, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val look = if (cell.isActive) {
        Modifier.background(colours.primary)
    } else {
        Modifier.border(1.dp, colours.outline, Shapes.value)
    }
    Box(modifier.unspoken().clip(Shapes.value).then(look).heightIn(min = CELL_HEIGHT), Alignment.Center) {
        val colour = if (cell.isActive) colours.onPrimary else colours.onSurfaceVariant
        FittingText(
            cell.label,
            MaterialTheme.typography.labelLarge,
            Modifier.padding(horizontal = 2.dp),
            colour,
            textAlign = TextAlign.Center
        )
    }
}
