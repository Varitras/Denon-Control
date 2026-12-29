package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.SpeakerView
import io.github.varitras.denoncontrol.core.TelevisionView
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.home.HeadphonesInstead
import io.github.varitras.denoncontrol.ui.home.channelsRow
import io.github.varitras.denoncontrol.ui.home.pictureRows
import io.github.varitras.denoncontrol.ui.home.soundRows
import io.github.varitras.denoncontrol.ui.parts.RoomPlan
import io.github.varitras.denoncontrol.ui.parts.SpeakerChoice
import io.github.varitras.denoncontrol.ui.parts.Table
import io.github.varitras.denoncontrol.ui.parts.ValueRow
import io.github.varitras.denoncontrol.ui.parts.isWithoutPicture
import io.github.varitras.denoncontrol.ui.parts.placedSpeakers
import io.github.varitras.denoncontrol.ui.parts.playingText
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.volumeText

/** High enough that no two speakers of any setup stand closer than a finger is wide. */
private val PLAN_HEIGHT = 320.dp
private val HEADPHONES_HEIGHT = 140.dp

@Composable
internal fun SpeakerPlan(view: ReceiverView) {
    val behind = Modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
    if (view.headphones != Headphones.NONE) {
        return HeadphonesInstead(view.headphones, behind.height(HEADPHONES_HEIGHT))
    }
    val placed = placedSpeakers(view.signal.speakers)
    if (placed.isEmpty()) return
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    Column(behind.padding(Spacing.gap).animateContentSize(), Arrangement.spacedBy(Spacing.gap)) {
        AboutSpeakers(view.signal, placed.map { it.first }.find { it.label == chosen })
        RoomPlan(
            placed,
            isLarge = true,
            Modifier.fillMaxWidth().height(PLAN_HEIGHT),
            SpeakerChoice(chosen) { chosen = if (chosen == it) null else it }
        )
    }
}

/** What is known of the [chosen] speaker; without one, what the plan leaves out. */
@Composable
private fun AboutSpeakers(signal: SignalView, chosen: SpeakerView?) = Column(
    Modifier.padding(horizontal = Spacing.gap).semantics { liveRegion = LiveRegionMode.Polite }
) {
    val small = MaterialTheme.typography.bodyMedium
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    if (chosen != null) {
        val arrives = if (chosen.takesPartIn) R.string.speaker_in_signal else R.string.speaker_not_in_signal
        Text(speakerName(chosen.label), style = MaterialTheme.typography.titleMedium)
        return@Column Text("${playingText(chosen)}, ${stringResource(arrives)}", color = quiet, style = small)
    }
    Text(stringResource(R.string.speakers_shapes), color = quiet, style = small)
    val withoutSpeaker = signal.speakers.filterNot { it.present }
    if (withoutSpeaker.isNotEmpty()) {
        val labels = withoutSpeaker.map { speakerName(it.label) }.joinToString()
        Text(stringResource(R.string.channels_without_speaker, labels), color = quiet, style = small)
    }
    val present = signal.speakers.filter { it.present }
    val unplaced = signal.skippedSpeakers.toInt() + present.size - placedSpeakers(present).size
    if (unplaced > 0) Text(stringResource(R.string.speakers_unplaced, unplaced), color = quiet, style = small)
}

@Composable
internal fun PictureTable(signal: SignalView) {
    val name = stringResource(R.string.signal_picture)
    if (!signal.isWithoutPicture) return Table(name, pictureRows(signal))
    val about = if (signal.kind == SignalKind.SOUND_ONLY) R.string.sound_only_source else R.string.value_no_signal
    Table(name, listOf(ValueRow(stringResource(R.string.hdmi), stringResource(about))))
}

@Composable
internal fun SoundTable(view: ReceiverView) =
    Table(stringResource(R.string.signal_sound), listOf(channelsRow(view.signal)) + soundRows(view))

@Composable
internal fun ReceiverTable(view: ReceiverView, volume: VolumeState) {
    val unknown = stringResource(R.string.value_unknown)
    val loudness = volumeText(volume)?.let { stringResource(R.string.volume_both, it.main, it.other) }
    val sleep = when (val sleep = view.main.sleep) {
        SleepView.Unknown -> unknown
        SleepView.Off -> stringResource(R.string.off)
        is SleepView.Minutes -> stringResource(R.string.minutes, sleep.minutes.toInt())
    }
    val rows = listOfNotNull(
        ValueRow(stringResource(R.string.receiver_model), view.model ?: unknown),
        ValueRow(stringResource(R.string.volume), loudness ?: unknown),
        ValueRow(stringResource(R.string.tile_room_correction), roomCorrectionNames(view.sound.room).first())
            .takeIf { view.sound.room != RoomCorrection.None },
        ValueRow(stringResource(R.string.sleep_timer), sleep)
    )
    Table(stringResource(R.string.station_receiver), rows)
}

private const val RATE_UNIT = "Gbps"

@Composable
internal fun TelevisionTable(television: TelevisionView) {
    val unknown = stringResource(R.string.value_unknown)
    val rate = television.dataRate?.let { told ->
        if (told.endsWith(RATE_UNIT)) stringResource(R.string.gigabits, told.removeSuffix(RATE_UNIT).trim()) else told
    }
    Table(
        stringResource(R.string.television_supports, television.output.toInt()),
        listOf(
            ValueRow(stringResource(R.string.resolution_up_to), television.bestResolution ?: unknown),
            ValueRow(stringResource(R.string.picture_hdr), television.hdr.joinToString().ifEmpty { unknown }),
            ValueRow(stringResource(R.string.data_rate_up_to), rate ?: unknown)
        )
    )
}
