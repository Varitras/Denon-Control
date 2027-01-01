package io.github.varitras.denoncontrol.ui.signal

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.HistoryEntry
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.TelevisionView
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.home.channelsRow
import io.github.varitras.denoncontrol.ui.home.historyRows
import io.github.varitras.denoncontrol.ui.home.pictureRows
import io.github.varitras.denoncontrol.ui.home.soundRows
import io.github.varitras.denoncontrol.ui.parts.Table
import io.github.varitras.denoncontrol.ui.parts.ValueRow
import io.github.varitras.denoncontrol.ui.parts.isWithoutPicture
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.sourceName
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

@Composable
internal fun HistoryTable(history: List<HistoryEntry>) =
    Table(stringResource(R.string.tile_history), historyRows(history), ifEmpty = stringResource(R.string.history_empty))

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
