package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.SpeakerGroup
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SpeakerView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.categoryChoices
import io.github.varitras.denoncontrol.ui.home.diracChoices
import io.github.varitras.denoncontrol.ui.home.sourceChoices
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.formatNames
import io.github.varitras.denoncontrol.ui.parts.inOrder
import io.github.varitras.denoncontrol.ui.parts.isWithoutPicture
import io.github.varitras.denoncontrol.ui.parts.readingText
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.shown
import io.github.varitras.denoncontrol.ui.parts.shownPicture
import io.github.varitras.denoncontrol.ui.parts.sourceIcon
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.parts.toldSampleRate
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.convertedBackground
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

/** One value of a station, under its name. */
private class StationValue(val name: String, val value: Shown)

/** The way from the player to TV and speakers, then every value in tables. */
@Composable
fun SignalValues(content: HomeContent, volume: VolumeState) {
    val signal = content.view.signal
    Column {
        PlayerStation(content)
        ReceiverStation(content)
        TelevisionStations(content)
        SpeakersStation(content)
    }
    PictureTable(signal)
    SoundTable(content.view)
    ReceiverTable(content.view, volume)
    content.view.televisions.forEach { TelevisionTable(it) }
}

@Composable
private fun PlayerStation(content: HomeContent) {
    val signal = content.view.signal
    val source = content.view.main.source
    val picture = if (signal.isWithoutPicture) {
        listOf(StationValue(stringResource(R.string.signal_picture), shownPicture(signal)))
    } else {
        listOf(
            arriving(R.string.signal_picture, signal.resolution),
            arriving(R.string.picture_hdr, signal.hdr),
            arriving(R.string.picture_colour_depth, signal.colourDepth)
        )
    }
    val sound = listOf(
        StationValue(stringResource(R.string.signal_sound), Shown(formatNames(signal.format).reversed())),
        StationValue(stringResource(R.string.sound_channels), Shown(readingText(signal.channelsIn))),
        StationValue(stringResource(R.string.sound_sample_rate), Shown(readingText(signal.toldSampleRate)))
    )
    Station(
        sourceIcon(source?.kind),
        source?.let { sourceName(it) } ?: stringResource(R.string.value_unknown),
        stringResource(R.string.station_player),
        sound + picture
    ) { ChoiceStrip(sourceChoices(content)) }
}

@Composable
private fun arriving(name: Int, value: VideoValue) = StationValue(stringResource(name), Shown(readingText(value.input)))

@Composable
private fun ReceiverStation(content: HomeContent) {
    val sound = content.view.sound
    val mode = sound.mode ?: stringResource(R.string.value_unknown)
    val values = listOfNotNull(
        StationValue(stringResource(R.string.sound_mode), Shown(mode)),
        StationValue(stringResource(R.string.tile_room_correction), Shown(roomCorrectionNames(sound.room)))
            .takeIf { sound.room != RoomCorrection.None }
    )
    Station(
        Icons.Rounded.Tune,
        stringResource(R.string.station_receiver),
        stringResource(R.string.station_receiver_about),
        values
    ) {
        ChoiceStrip(categoryChoices(content))
        val room = sound.room
        if (room is RoomCorrection.Dirac && room.slots.isNotEmpty()) ChoiceStrip(diracChoices(room, content))
    }
}

/** The receiver sends every TV the same picture. */
@Composable
private fun TelevisionStations(content: HomeContent) {
    val signal = content.view.signal
    val isSent = signal.resolution.output is Reading.Value
    val isExpected = !signal.isWithoutPicture && content.view.televisions.isNotEmpty()
    if (!isSent && !isExpected) return
    val values = listOf(
        StationValue(stringResource(R.string.signal_picture), shown(signal.resolution)),
        StationValue(stringResource(R.string.picture_hdr), shown(signal.hdr)),
        StationValue(stringResource(R.string.picture_colour_space), shown(signal.colourSpace))
    )
    val name = stringResource(R.string.station_television)
    val outputs = content.view.televisions.map { stringResource(R.string.hdmi_output, it.output.toInt()) }
    outputs.ifEmpty { listOf(null) }.forEach { Station(Icons.Rounded.Tv, name, it, values) }
}

@Composable
private fun SpeakersStation(content: HomeContent) {
    val signal = content.view.signal
    val headphones = content.view.headphones
    val (present, missing) = signal.speakers.inOrder().partition { it.present }
    val (playing, silent) = present.partition { it.plays }
    val count = stringResource(R.string.speakers_count, playing.size, present.size)
    val about = when {
        headphones == Headphones.BLUETOOTH -> stringResource(R.string.headphones_bluetooth)
        headphones == Headphones.PLUGGED_IN -> stringResource(R.string.headphones_plugged_in)
        present.isEmpty() -> null
        signal.channelsOut is Reading.Value -> "${readingText(signal.channelsOut)}, $count"
        else -> count
    }
    Station(
        Icons.Rounded.SpeakerGroup,
        stringResource(R.string.station_speakers),
        about,
        emptyList(),
        isLast = true,
        below = { if (headphones == Headphones.NONE) SpeakerList(playing, silent, missing) }
    )
}

/** The speakers that play, then in one line each those that do not and the channels nobody plays. */
@Composable
private fun SpeakerList(playing: List<SpeakerView>, silent: List<SpeakerView>, missing: List<SpeakerView>) = Column(
    Modifier.padding(start = NAME_PADDING),
    Arrangement.spacedBy(Spacing.gap)
) {
    FlowRow(
        // One stop for a screen reader, not a dozen.
        Modifier.semantics(mergeDescendants = true) {},
        Arrangement.spacedBy(CHIP_GAP),
        Arrangement.spacedBy(CHIP_GAP)
    ) {
        playing.forEach {
            FittingText(
                speakerName(it.label),
                MaterialTheme.typography.labelLarge,
                Modifier
                    .clip(Shapes.value)
                    .background(MaterialTheme.colorScheme.surfaceContainer)
                    .padding(10.dp, 6.dp)
            )
        }
    }
    QuietList(R.string.speakers_silent, silent)
    QuietList(R.string.channels_without_speaker, missing)
}

@Composable
private fun QuietList(text: Int, speakers: List<SpeakerView>) {
    if (speakers.isEmpty()) return
    val names = speakers.map { speakerName(it.label) }.joinToString()
    Text(
        stringResource(text, names),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant
    )
}

private val ICON_SIDE = 44.dp
private val LINE_WIDTH = 3.dp
private const val TURN_MILLISECONDS = 200

/** So that the name does not touch the edge of what lights up under a finger. */
private val NAME_PADDING = 8.dp
private val CHIP_GAP = 6.dp
private const val HALF_TURN = 180f

/** One stop on the way; [details] open on a tap. */
@Composable
private fun Station(
    icon: ImageVector,
    name: String,
    about: String?,
    values: List<StationValue>,
    isLast: Boolean = false,
    below: @Composable () -> Unit = {},
    details: (@Composable () -> Unit)? = null
) {
    var isOpen by rememberSaveable { mutableStateOf(false) }
    val colours = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().drawBehind {
            if (isLast) return@drawBehind
            val middle = ICON_SIDE.toPx() / 2
            drawLine(colours.primary, Offset(middle, middle), Offset(middle, size.height), LINE_WIDTH.toPx())
        }
    ) {
        Box(Modifier.size(ICON_SIDE).clip(Shapes.button).background(colours.primary), Alignment.Center) {
            Icon(icon, null, tint = colours.onPrimary)
        }
        Column(
            Modifier
                .weight(1f)
                .padding(start = 6.dp, bottom = if (isLast) 0.dp else 14.dp)
                .animateContentSize(tween(TURN_MILLISECONDS)),
            Arrangement.spacedBy(Spacing.gap)
        ) {
            StationName(name, about, isOpen, toggle = details?.let { { isOpen = !isOpen } })
            if (values.isNotEmpty()) {
                FlowRow(
                    Modifier.padding(start = NAME_PADDING),
                    horizontalArrangement = Arrangement.spacedBy(CHIP_GAP),
                    verticalArrangement = Arrangement.spacedBy(CHIP_GAP)
                ) { values.forEach { ValueChip(it) } }
            }
            below()
            if (isOpen && details != null) {
                Column(Modifier.padding(start = NAME_PADDING), Arrangement.spacedBy(Spacing.gap)) { details() }
            }
        }
    }
}

@Composable
private fun StationName(name: String, about: String?, isOpen: Boolean, toggle: (() -> Unit)?) {
    val colours = MaterialTheme.colorScheme
    val state = stringResource(if (isOpen) R.string.expanded else R.string.collapsed)
    val button = toggle?.let {
        val label = stringResource(if (isOpen) R.string.collapse else R.string.expand)
        Modifier
            .clickable(onClickLabel = label, role = Role.Button, onClick = it)
            .semantics { stateDescription = state }
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clip(Shapes.button)
            .then(button ?: Modifier)
            .semantics(mergeDescendants = true) { heading() }
            .heightIn(min = Sizes.touch)
            .padding(start = NAME_PADDING),
        Arrangement.spacedBy(Spacing.gap),
        Alignment.CenterVertically
    ) {
        Column(Modifier.weight(1f)) {
            val style = MaterialTheme.typography.titleLarge.copy(fontSize = 20.sp)
            FittingText(name, style)
            about?.let { FittingText(it, MaterialTheme.typography.bodyMedium, colour = colours.onSurfaceVariant) }
        }
        if (toggle == null) return@Row
        val turn by animateFloatAsState(if (isOpen) HALF_TURN else 0f, tween(TURN_MILLISECONDS))
        Icon(
            Icons.Rounded.ExpandMore,
            null,
            Modifier.padding(horizontal = Spacing.gap).rotate(turn),
            tint = colours.onSurfaceVariant
        )
    }
}

@Composable
private fun ValueChip(shown: StationValue) {
    val colours = MaterialTheme.colorScheme
    val isConverted = shown.value.isConverted
    val behind = if (isConverted) colours.convertedBackground else colours.surfaceContainer
    Column(
        Modifier
            .clip(Shapes.value)
            .background(behind)
            .semantics(mergeDescendants = true) {}
            .padding(12.dp, 7.dp)
    ) {
        FittingText(shown.name, MaterialTheme.typography.labelMedium, colour = colours.onSurfaceVariant)
        FittingText(
            shown.value.texts,
            MaterialTheme.typography.titleMedium.withTabularDigits,
            colour = if (isConverted) colours.tertiary else colours.onSurface,
            spoken = shown.value.spoken
        )
    }
}
