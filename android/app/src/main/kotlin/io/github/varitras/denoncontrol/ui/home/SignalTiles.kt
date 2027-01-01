package io.github.varitras.denoncontrol.ui.home

import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.HistoryEntry
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.ValueRow
import io.github.varitras.denoncontrol.ui.parts.formatNames
import io.github.varitras.denoncontrol.ui.parts.isWithoutPicture
import io.github.varitras.denoncontrol.ui.parts.readingText
import io.github.varitras.denoncontrol.ui.parts.rememberMeasurer
import io.github.varitras.denoncontrol.ui.parts.roomCorrectionNames
import io.github.varitras.denoncontrol.ui.parts.shown
import io.github.varitras.denoncontrol.ui.parts.shownPicture
import io.github.varitras.denoncontrol.ui.parts.toldSampleRate
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType
import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter

private const val COLOUR_FORMAT_FAMILY = "YCbCr "

/** One value under its name, beside each other in a tile of two columns, centred in one of one. */
@Composable
fun SingleValue(names: List<String>, value: Shown, isNarrow: Boolean) {
    val colours = MaterialTheme.colorScheme
    val padding = if (isNarrow) Modifier.padding(NARROW_PADDING, Spacing.gap) else Modifier.padding(18.dp, Spacing.gap)
    val align = if (isNarrow) TextAlign.Center else null
    Column(Modifier.fillMaxSize().then(padding), Arrangement.Center) {
        FittingText(
            names,
            if (isNarrow) TileType.narrowName else TileType.name,
            Modifier.fillMaxWidth(),
            colours.onSurfaceVariant,
            textAlign = align
        )
        FittingText(
            value.texts,
            if (isNarrow) TileType.narrowValue else TileType.value,
            Modifier.fillMaxWidth(),
            if (value.isConverted) colours.tertiary else colours.onSurface,
            maxLines = 2,
            textAlign = align,
            spoken = value.spoken
        )
    }
}

private val NARROW_PADDING = 9.dp

@Composable
fun SingleValue(name: String, value: Shown, isNarrow: Boolean) = SingleValue(listOf(name), value, isNarrow)

/** A title, the most important value in large and the others below it. */
@Composable
private fun ValueTile(title: String, main: Shown, rows: List<ValueRow>) {
    val colours = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(Spacing.tile, 14.dp)) {
        FittingText(title, TileType.name, colour = colours.onSurfaceVariant)
        FittingText(
            main.texts,
            TileType.value,
            colour = if (main.isConverted) colours.tertiary else colours.onSurface,
            spoken = main.spoken
        )
        ValueRows(rows, Modifier.weight(1f).padding(top = 6.dp))
    }
}

@Composable
fun SoundTile(view: ReceiverView, isLow: Boolean) {
    val signal = view.signal
    val title = stringResource(R.string.signal_sound)
    val format = Shown(formatNames(signal.format))
    if (isLow) return SingleValue(title, format, isNarrow = false)
    ValueTile(
        title,
        format,
        listOf(
            ValueRow(stringResource(R.string.signal_in_short), readingText(signal.channelsIn)),
            ValueRow(stringResource(R.string.signal_out_short), readingText(signal.channelsOut)),
            ValueRow(stringResource(R.string.sample_rate_short), readingText(signal.toldSampleRate)),
            ValueRow(stringResource(R.string.room_short), roomCorrectionNames(view.sound.room).last())
        )
    )
}

@Composable
fun PictureTile(signal: SignalView, isLow: Boolean) {
    val title = stringResource(R.string.signal_picture)
    val picture = shownPicture(signal)
    if (isLow) return SingleValue(title, picture, isNarrow = false)
    if (signal.isWithoutPicture) {
        val row = ValueRow(stringResource(R.string.hdmi), stringResource(R.string.sound_only))
        return ValueTile(title, picture, listOf(row).filter { signal.kind == SignalKind.SOUND_ONLY })
    }
    val arriving = ValueRow(stringResource(R.string.signal_in_short), readingText(signal.resolution.input))
    // Both sides are there: one in large, the other in the first row.
    val leaving = Shown(listOf(readingText(signal.resolution.output)), isConverted = true)
    val rows = listOfNotNull(
        arriving.takeIf { picture.isConverted },
        ValueRow(stringResource(R.string.picture_hdr), leavingText(signal.hdr)),
        ValueRow(stringResource(R.string.colour_depth_short), leavingText(signal.colourDepth)),
        ValueRow(
            stringResource(R.string.colour_space_short),
            leavingText(signal.colourSpace).removePrefix(COLOUR_FORMAT_FAMILY)
        ),
        // Named for wide colour only, so without a value there is nothing to say.
        ValueRow(stringResource(R.string.colorimetry_short), leavingText(signal.colorimetry))
            .takeIf { signal.colorimetry.output is Reading.Value }
    )
    ValueTile(title, if (picture.isConverted) leaving else picture, rows)
}

/** What goes to the TV, else what arrives. */
@Composable
private fun leavingText(value: VideoValue): String =
    readingText(if (value.output is Reading.Value) value.output else value.input)

private const val ROWS_IN_TABLE = 8
private const val ROWS_IN_LOW_TABLE = 4

@Composable
fun InAndOutTile(view: ReceiverView, height: Int) {
    if (height == 1) return InAndOutLine(view.signal)
    val signal = view.signal
    val picture = if (signal.isWithoutPicture) {
        listOf(ValueRow(stringResource(R.string.signal_picture), shownPicture(signal).spoken))
    } else {
        pictureRows(signal)
    }
    ValueTable(
        stringResource(R.string.signal),
        // In large type more rows would only make all of them small.
        (listOf(channelsRow(signal)) + picture + soundRows(view))
            .take(if (height == 2) ROWS_IN_LOW_TABLE else ROWS_IN_TABLE),
        Modifier.fillMaxSize().padding(18.dp, 12.dp)
    )
}

@Composable
fun pictureRows(signal: SignalView): List<ValueRow> = listOf(
    tableRow(stringResource(R.string.picture_resolution), signal.resolution),
    tableRow(stringResource(R.string.picture_hdr), signal.hdr),
    tableRow(stringResource(R.string.picture_colour_space), signal.colourSpace),
    tableRow(stringResource(R.string.picture_colour_depth), signal.colourDepth),
    tableRow(stringResource(R.string.colorimetry), signal.colorimetry)
)

@Composable
fun channelsRow(signal: SignalView): ValueRow =
    tableRow(stringResource(R.string.sound_channels), signal.channelsIn, signal.channelsOut)

@Composable
fun soundRows(view: ReceiverView): List<ValueRow> = listOf(
    ValueRow(stringResource(R.string.sound_format), readingText(view.signal.format)),
    ValueRow(stringResource(R.string.sound_mode), view.sound.mode ?: stringResource(R.string.value_unknown)),
    ValueRow(stringResource(R.string.sound_sample_rate), readingText(view.signal.toldSampleRate)),
    ValueRow(stringResource(R.string.channel_layout), readingText(view.signal.layout))
)

@Composable
private fun tableRow(name: String, value: VideoValue) = tableRow(name, value.input, value.output)

@Composable
private fun tableRow(name: String, input: Reading, output: Reading) = ValueRow(
    name,
    readingText(input),
    readingText(output),
    isConverted = shown(input, output).isConverted
)

@Composable
private fun InAndOutLine(signal: SignalView) = Row(
    Modifier.fillMaxSize().padding(horizontal = 18.dp),
    Arrangement.spacedBy(Spacing.gap),
    Alignment.CenterVertically
) {
    val channels = shown(signal.channelsIn, signal.channelsOut)
    listOfNotNull(
        stringResource(R.string.signal_sound) to Shown(formatNames(signal.format)),
        stringResource(R.string.sound_channels) to channels,
        stringResource(R.string.sample_rate_short) to Shown(readingText(signal.toldSampleRate)),
        (stringResource(R.string.signal_picture) to shownPicture(signal)).takeUnless { signal.isWithoutPicture }
    ).forEach { (name, value) ->
        val colours = MaterialTheme.colorScheme
        Column(Modifier.weight(1f)) {
            FittingText(name, TileType.narrowName, colour = colours.onSurfaceVariant)
            FittingText(
                value.texts,
                TileType.table,
                colour = if (value.isConverted) colours.tertiary else colours.onSurface,
                maxLines = 2,
                spoken = value.spoken
            )
        }
    }
}

/** What arrived when, from the full wording to the shortest. */
@Composable
private fun signalNames(entry: HistoryEntry): List<String> {
    val formats = formatNames(entry.format)
    // The receiver names some even while nothing arrives.
    val told = entry.channels.takeIf { entry.format != Reading.NoSignal }
    val channels = (told as? Reading.Value)?.let { readingText(it) }
    val sounds = formats.map { listOfNotNull(it, channels).joinToString(" ") }
    val last = if (entry.resolution is Reading.Value) entry.resolution else entry.sampleRate
    val full = if (last is Reading.Value) sounds.map { "$it, ${readingText(last)}" } else emptyList()
    return full + sounds.last() + formats.last()
}

/** For a table, which has room for the full wording; the newest comes first. */
@Composable
internal fun historyRows(history: List<HistoryEntry>): List<ValueRow> {
    val format = rememberTimeFormat()
    return history.take(MOST_ENTRIES).map { ValueRow(format.timeOf(it), signalNames(it).first()) }
}

@Composable
fun HistoryTile(history: List<HistoryEntry>, isWide: Boolean) {
    val colours = MaterialTheme.colorScheme
    Column(Modifier.fillMaxSize().padding(Spacing.tile, 14.dp)) {
        FittingText(stringResource(R.string.tile_history), TileType.name, colour = colours.onSurfaceVariant)
        if (history.isEmpty()) {
            return@Column FittingText(stringResource(R.string.history_empty), TileType.row, maxLines = 2)
        }
        BoxWithConstraints(Modifier.weight(1f)) {
            val what = TileType.row
            val time = TileType.narrowName
            val density = LocalDensity.current
            val entry = with(density) { what.lineHeight.toDp() + if (isWide) 0.dp else time.lineHeight.toDp() }
            val count = ((maxHeight + ENTRY_GAP) / (entry + ENTRY_GAP)).toInt().coerceIn(1, MOST_ENTRIES)
            // The first entries stand where they do in a full list.
            val apart = ((maxHeight - entry * count) / count).coerceAtLeast(0.dp)
            Column(Modifier.fillMaxSize().padding(top = apart / 2), Arrangement.spacedBy(apart)) {
                history.take(count).forEach { HistoryLine(it, isWide, what, time) }
            }
        }
    }
}

private val ENTRY_GAP = 2.dp
private val LATE_EVENING = LocalTime.of(22, 0, 0)
private const val MOST_ENTRIES = 5

@Composable
private fun HistoryLine(entry: HistoryEntry, isWide: Boolean, what: TextStyle, time: TextStyle) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val format = rememberTimeFormat()
    val at = format.timeOf(entry)
    if (!isWide) {
        return Column {
            FittingText(signalNames(entry), what)
            FittingText(at, time, colour = quiet)
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(Spacing.page), verticalAlignment = Alignment.CenterVertically) {
        val measurer = rememberMeasurer()
        val density = LocalDensity.current
        // As wide as any time, so that what comes after it stands in line.
        val width = remember(measurer, what, density, format) {
            with(density) { measurer.measure(format.format(LATE_EVENING), what).size.width.toDp() }
        }
        FittingText(at, what, Modifier.width(width), quiet)
        FittingText(signalNames(entry), what, Modifier.weight(1f))
    }
}

private fun DateTimeFormatter.timeOf(entry: HistoryEntry): String =
    format(Instant.ofEpochMilli(entry.atUnixMs.toLong()).atZone(ZoneId.systemDefault()))

/** Formats a time of day to the second, on a clock of 24 or 12 hours as set on the phone. */
@Composable
private fun rememberTimeFormat(): DateTimeFormatter {
    val locale = LocalConfiguration.current.locales[0]
    val is24Hours = DateFormat.is24HourFormat(LocalContext.current)
    return remember(locale, is24Hours) {
        val pattern = DateFormat.getBestDateTimePattern(locale, if (is24Hours) "Hms" else "hmsa")
        DateTimeFormatter.ofPattern(pattern, locale)
    }
}
