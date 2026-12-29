package io.github.varitras.denoncontrol.ui.start

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

/** What arrives, what leaves and what plays, in plain tables. */
@Composable
fun StartPage(view: ReceiverView, modifier: Modifier = Modifier) {
    Column(modifier, Arrangement.spacedBy(Spacing.gap)) {
        view.playing?.let { NowPlaying(it) }
        Values(stringResource(R.string.signal_sound), soundRows(view))
        Values(stringResource(R.string.signal_picture), pictureRows(view.signal))
    }
}

/** [out] only where the receiver sends something else than what arrives. */
private class ValueRow(val name: String, val value: Reading, val out: Reading? = null)

@Composable
private fun soundRows(view: ReceiverView): List<ValueRow> {
    val signal = view.signal
    val changedChannels =
        signal.channelsOut.takeIf {
            it is Reading.Value && signal.channelsIn is Reading.Value && it != signal.channelsIn
        }
    return listOf(
        ValueRow(stringResource(R.string.source), view.main.source?.name.asReading()),
        ValueRow(stringResource(R.string.sound_format), signal.format),
        ValueRow(stringResource(R.string.sound_channels), signal.channelsIn, changedChannels),
        ValueRow(stringResource(R.string.sound_sample_rate), signal.sampleRate),
        ValueRow(stringResource(R.string.sound_mode), view.sound.mode.asReading())
    )
}

@Composable
private fun pictureRows(signal: SignalView): List<ValueRow> = listOf(
    videoRow(stringResource(R.string.picture_resolution), signal.resolution),
    videoRow(stringResource(R.string.picture_hdr), signal.hdr),
    videoRow(stringResource(R.string.picture_colour_depth), signal.colourDepth),
    videoRow(stringResource(R.string.picture_colour_space), signal.colourSpace)
)

private fun videoRow(name: String, value: VideoValue) =
    ValueRow(name, value.input, value.output.takeIf { value.isConverted })

private fun String?.asReading(): Reading = if (this == null) Reading.Unknown else Reading.Value(this)

@Composable
private fun readingText(reading: Reading): String = when (reading) {
    Reading.Unknown -> stringResource(R.string.value_unknown)
    Reading.NoSignal -> stringResource(R.string.value_no_signal)
    is Reading.Value -> reading.text
}

@Composable
private fun NowPlaying(playing: PlayingView) {
    val title = playing.title ?: playing.station ?: return
    val by = listOfNotNull(playing.artist, playing.album).joinToString(" · ")
    Tile(stringResource(R.string.now_playing)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        if (by.isNotEmpty()) Text(by, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Values(title: String, rows: List<ValueRow>) = Tile(title) {
    rows.forEachIndexed { index, row ->
        if (index > 0) HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
        ValueLine(row)
    }
}

@Composable
private fun ValueLine(row: ValueRow) {
    val colours = MaterialTheme.colorScheme
    val value = readingText(row.value)
    val out = row.out?.let { readingText(it) }
    val shown = if (out == null) value else stringResource(R.string.value_converted, value, out)
    val spoken = if (out == null) value else stringResource(R.string.value_converted_spoken, value, out)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 40.dp).semantics(mergeDescendants = true) {},
        Arrangement.spacedBy(Spacing.page),
        Alignment.CenterVertically
    ) {
        Text(row.name, color = colours.onSurfaceVariant)
        Text(
            shown,
            Modifier.weight(1f).semantics { contentDescription = spoken },
            style = MaterialTheme.typography.titleMedium.withTabularDigits,
            color = if (out == null) colours.onSurface else colours.tertiary,
            textAlign = TextAlign.End
        )
    }
}

@Composable
private fun Tile(title: String, content: @Composable () -> Unit) = Column(
    Modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .padding(Spacing.tile, 14.dp)
) {
    Text(
        title,
        Modifier.semantics { heading() },
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant
    )
    content()
}
