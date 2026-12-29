package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Weekend
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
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
 * [height] whose outermost cells end at its edge. A screen that turns passes through sizes without
 * any room.
 */
internal fun cellSize(places: List<Offset>, width: Dp, height: Dp, largest: Dp): Dp {
    // Two middles are (extent - cell) * distance apart, which has to be a cell and the gap.
    fun room(extent: Dp, distance: Float) = (extent * distance - CELL_GAP) / (1 + distance)
    val pairs = places.flatMapIndexed { index, one -> places.drop(index + 1).map { one to it } }
    return pairs.fold(largest) { size, (one, other) ->
        min(size, maxOf(room(width, abs(one.x - other.x)), room(height, abs(one.y - other.y))))
    }.coerceAtLeast(0.dp)
}

/** The speakers of the setup this version knows a place for. */
internal fun placedSpeakers(speakers: List<SpeakerView>): List<Pair<SpeakerView, Offset>> {
    val present = speakers.filter { it.present }
    val labels = present.map { it.label }.toSet()
    return present.mapNotNull { speaker -> placeOf(speaker.label, labels)?.let { speaker to it } }
}

/** Tells which speaker of a plan is [chosen], and of a tap on one. */
class SpeakerChoice(val chosen: String?, val choose: (String) -> Unit)

private val CHOSEN_BORDER = 3.dp
private val SILENT_BORDER = 1.5.dp

/** Square stands on the floor, round hangs above. With a [choice] every speaker is a button. */
@Composable
internal fun RoomPlan(
    speakers: List<Pair<SpeakerView, Offset>>,
    isLarge: Boolean,
    modifier: Modifier,
    choice: SpeakerChoice? = null
) = BoxWithConstraints(modifier) {
    val largest = if (isLarge) 48.dp else 24.dp
    val cell = cellSize(speakers.map { it.second }, maxWidth, maxHeight, largest)
    val room = Offset((maxWidth - cell).value, (maxHeight - cell).value)
    val seat = if (isLarge) 40.dp else 22.dp
    Icon(
        Icons.Rounded.Weekend,
        null,
        Modifier.offset((maxWidth - seat) * SEAT.x, (maxHeight - seat) * SEAT.y).size(seat),
        tint = MaterialTheme.colorScheme.outline
    )
    speakers.forEach { (speaker, place) ->
        Speaker(speaker, cell, isLarge, Modifier.offset((room.x * place.x).dp, (room.y * place.y).dp), choice)
    }
}

@Composable
private fun Speaker(speaker: SpeakerView, cell: Dp, isLarge: Boolean, modifier: Modifier, choice: SpeakerChoice?) {
    val colours = MaterialTheme.colorScheme
    val shape = if (isAbove(speaker.label)) CircleShape else RoundedCornerShape(cell * CORNER)
    val name = speakerName(speaker.label)
    val state = playingText(speaker)
    val isChosen = choice?.chosen == speaker.label
    val button = choice?.let {
        Modifier
            .selectable(isChosen, role = Role.Button) { it.choose(speaker.label) }
            .semantics {
                contentDescription = name
                stateDescription = state
            }
    }
    // A silent speaker is hollow, so that colour alone does not tell the two apart.
    val edge = when {
        isChosen -> Modifier.border(CHOSEN_BORDER, colours.tertiary, shape)
        speaker.plays -> Modifier
        else -> Modifier.border(SILENT_BORDER, colours.outline, shape)
    }
    Box(
        modifier
            .size(cell)
            .clip(shape)
            .then(if (speaker.plays) Modifier.background(colours.primary) else Modifier)
            .then(edge)
            .then(button ?: Modifier),
        Alignment.Center
    ) {
        if (!isLarge) return@Box
        val colour = if (speaker.plays) colours.onPrimary else colours.onSurfaceVariant
        FittingText(speaker.label, TileType.table, Modifier.padding(horizontal = 4.dp), colour)
    }
}
