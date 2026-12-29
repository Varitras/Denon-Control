package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.Headphones
import androidx.compose.material.icons.rounded.Weekend
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SpeakerView
import io.github.varitras.denoncontrol.ui.theme.TileType
import kotlin.math.abs

/** Seen from above, the screen on top; 0 to 1 across and down. */
private val PLACES = mapOf(
    "FL" to Offset(.17f, .13f),
    "C" to Offset(.5f, .06f),
    "FR" to Offset(.83f, .13f),
    "FWL" to Offset(.08f, .36f),
    "FWR" to Offset(.92f, .36f),
    "SW" to Offset(.92f, .35f),
    "SL" to Offset(.08f, .60f),
    "SR" to Offset(.92f, .60f),
    "SBL" to Offset(.24f, .97f),
    "SB" to Offset(.5f, .97f),
    "SBR" to Offset(.76f, .97f),
    "CH" to Offset(.5f, .26f),
    "TS" to Offset(.5f, .77f)
)

/** Beside a wide speaker the usual place of the subwoofer is taken. */
private val SUBWOOFER_ASIDE = Offset(.335f, .03f)
private const val SUBWOOFER = "SW"
private const val WIDE_RIGHT = "FWR"

/** The receiver shows one pair above for each of these, whichever kind it is; on the left. */
private val ABOVE = mapOf(
    listOf("FHL", "TFL", "FDL") to Offset(.33f, .36f),
    listOf("SHL", "TML", "SDL") to Offset(.27f, .55f),
    listOf("RHL", "TRL", "BDL") to Offset(.35f, .74f)
)
private val ABOVE_IN_THE_MIDDLE = setOf("CH", "TS")

private val SEAT = Offset(.5f, .55f)

/** Of its cell. */
private const val CORNER = 0.25f
private val CELL_GAP = 2.dp

/** Where the speaker [label] belongs, `null` for one this version does not know. */
internal fun placeOf(label: String, labels: Set<String>): Offset? {
    if (label == SUBWOOFER && WIDE_RIGHT in labels) return SUBWOOFER_ASIDE
    PLACES[label]?.let { return it }
    ABOVE.forEach { (kinds, place) ->
        if (label in kinds) return place
        if (kinds.any { it.dropLast(1) + "R" == label }) return Offset(1f - place.x, place.y)
    }
    return null
}

private fun isAbove(label: String) = label in ABOVE_IN_THE_MIDDLE || label !in PLACES

/**
 * The largest cell, [largest] at most, with which no two of [places] touch on a plan of [width] by
 * [height] whose outermost cells end at its edge.
 */
internal fun cellSize(places: List<Offset>, width: Dp, height: Dp, largest: Dp): Dp {
    // Two middles are (extent - cell) * distance apart, which has to be a cell and the gap.
    fun room(extent: Dp, distance: Float) = (extent * distance - CELL_GAP) / (1 + distance)
    val pairs = places.flatMapIndexed { index, one -> places.drop(index + 1).map { one to it } }
    return pairs.fold(largest) { size, (one, other) ->
        min(size, maxOf(room(width, abs(one.x - other.x)), room(height, abs(one.y - other.y))))
    }
}

@Composable
fun SpeakersTile(view: ReceiverView, isLarge: Boolean) {
    when (view.headphones) {
        Headphones.PLUGGED_IN -> return InsteadOfSpeakers(R.string.headphones_plugged_in, isBluetooth = false)
        Headphones.BLUETOOTH -> return InsteadOfSpeakers(R.string.headphones_bluetooth, isBluetooth = true)
        Headphones.NONE -> Unit
    }
    val present = view.signal.speakers.filter { it.present }
    val labels = present.map { it.label }.toSet()
    val placed = present.mapNotNull { speaker -> placeOf(speaker.label, labels)?.let { speaker to it } }
    if (placed.isEmpty()) {
        val unknown = Shown(stringResource(R.string.value_unknown))
        return SingleValue(stringResource(R.string.tile_speakers), unknown, isNarrow = false)
    }
    val name = stringResource(R.string.tile_speakers)
    val playing = stringResource(
        R.string.speakers_playing,
        present.filter { it.plays }.joinToString { it.label }
    )
    val unplaced = view.signal.skippedSpeakers.toInt() + present.size - placed.size
    Column(Modifier.fillMaxSize().padding(8.dp)) {
        RoomPlan(
            placed,
            isLarge,
            Modifier.weight(1f).clearAndSetSemantics { contentDescription = "$name. $playing" }
        )
        if (unplaced > 0) {
            FittingText(
                stringResource(R.string.speakers_unplaced, unplaced),
                TileType.narrowName,
                Modifier.align(Alignment.CenterHorizontally),
                MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

/** Square stands on the floor, round hangs above. */
@Composable
private fun RoomPlan(speakers: List<Pair<SpeakerView, Offset>>, isLarge: Boolean, modifier: Modifier) =
    BoxWithConstraints(modifier) {
        val colours = MaterialTheme.colorScheme
        val largest = if (isLarge) 48.dp else 24.dp
        val cell = cellSize(speakers.map { it.second }, maxWidth, maxHeight, largest)
        val room = Offset((maxWidth - cell).value, (maxHeight - cell).value)
        val seat = if (isLarge) 40.dp else 22.dp
        Icon(
            Icons.Rounded.Weekend,
            null,
            Modifier.offset((maxWidth - seat) * SEAT.x, (maxHeight - seat) * SEAT.y).size(seat),
            tint = colours.outline
        )
        speakers.forEach { (speaker, place) ->
            val shape = if (isAbove(speaker.label)) CircleShape else RoundedCornerShape(cell * CORNER)
            Box(
                Modifier
                    .offset((room.x * place.x).dp, (room.y * place.y).dp)
                    .size(cell)
                    .clip(shape)
                    .background(if (speaker.plays) colours.primary else colours.surfaceContainerHighest),
                Alignment.Center
            ) {
                if (!isLarge) return@Box
                val colour = if (speaker.plays) colours.onPrimary else colours.onSurfaceVariant
                FittingText(speaker.label, TileType.table, Modifier.padding(horizontal = 4.dp), colour)
            }
        }
    }

@Composable
private fun InsteadOfSpeakers(text: Int, isBluetooth: Boolean) = Column(
    Modifier.fillMaxSize().padding(14.dp),
    Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
    Alignment.CenterHorizontally
) {
    val icon = if (isBluetooth) Icons.Rounded.Bluetooth else Icons.Rounded.Headphones
    Icon(icon, null, Modifier.size(40.dp), tint = MaterialTheme.colorScheme.primary)
    FittingText(
        stringResource(text),
        MaterialTheme.typography.titleMedium,
        maxLines = 3,
        textAlign = TextAlign.Center
    )
}
