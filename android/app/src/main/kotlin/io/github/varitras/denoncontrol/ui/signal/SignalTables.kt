package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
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
import io.github.varitras.denoncontrol.ui.home.channelsRow
import io.github.varitras.denoncontrol.ui.home.pictureRows
import io.github.varitras.denoncontrol.ui.home.soundRows
import io.github.varitras.denoncontrol.ui.parts.Table
import io.github.varitras.denoncontrol.ui.parts.ValueRow
import io.github.varitras.denoncontrol.ui.parts.inOrder
import io.github.varitras.denoncontrol.ui.parts.isWithoutPicture
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.volumeText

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

/** Which speakers play, which do not and which channels have none; headphones silence them all. */
@Composable
internal fun SpeakersTable(view: ReceiverView) {
    val headphones = when (view.headphones) {
        Headphones.BLUETOOTH -> stringResource(R.string.headphones_bluetooth)
        Headphones.PLUGGED_IN -> stringResource(R.string.headphones_plugged_in)
        Headphones.NONE -> null
    }
    val (present, missing) = view.signal.speakers.inOrder().partition { it.present }
    val (playing, silent) = present.partition { it.plays }
    val count = stringResource(R.string.speakers_count, playing.size, present.size).takeIf { present.isNotEmpty() }
    val active = headphones ?: count ?: stringResource(R.string.value_unknown)
    val named = if (headphones == null) {
        listOfNotNull(
            speakersRow(R.string.speakers_playing, playing),
            speakersRow(R.string.speakers_silent, silent),
            speakersRow(R.string.channels_without_speaker, missing)
        )
    } else {
        emptyList()
    }
    Table(
        stringResource(R.string.speakers),
        listOf(ValueRow(stringResource(R.string.speakers_active), active)) + named
    )
}

@Composable
private fun speakersRow(name: Int, speakers: List<SpeakerView>): ValueRow? {
    if (speakers.isEmpty()) return null
    return ValueRow(stringResource(name), speakers.map { speakerName(it.label) }.joinToString())
}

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
        ValueRow(stringResource(R.string.source), view.main.source?.let { sourceName(it) } ?: unknown),
        ValueRow(stringResource(R.string.receiver_model), view.model ?: unknown),
        ValueRow(stringResource(R.string.volume), loudness ?: unknown),
        ValueRow(stringResource(R.string.tile_room_correction), roomCorrectionNames(view.sound.room).first())
            .takeIf { view.sound.room != RoomCorrection.None },
        ValueRow(stringResource(R.string.sleep_timer), sleep)
    )
    Table(stringResource(R.string.receiver_table), rows)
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
