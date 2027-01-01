package io.github.varitras.denoncontrol.ui.sound

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.EqualizerCurveView
import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.EqualizerView
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceGrid
import io.github.varitras.denoncontrol.ui.parts.ChoiceStrip
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Note
import io.github.varitras.denoncontrol.ui.parts.Question
import io.github.varitras.denoncontrol.ui.parts.QuestionDialog
import io.github.varitras.denoncontrol.ui.parts.greyedUnless
import io.github.varitras.denoncontrol.ui.parts.rememberFingerValue
import io.github.varitras.denoncontrol.ui.parts.speakerGroupName
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.setting.SettingGroup
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits
import io.github.varitras.denoncontrol.ui.writtenNumber
import kotlin.math.abs
import kotlin.math.roundToInt

private const val TENTHS = 10
private const val KILOHERTZ = 1_000
private const val THOUSANDS = "k"
private val LOWEST_BAND = 200.dp
private val HIGHEST_BAND = 300.dp

/** What stands above and below the bands on an upright phone. */
private val AROUND_THE_BANDS = 640.dp
private val BAND_GAP = 5.dp
private val MARK_HEIGHT = 6.dp

/** Keeps the numbers of two bands apart when the text is large. */
private val NUMBER_MARGIN = 2.dp

/** The switch of the graphic EQ and its curves. What is locked can still be read. */
@Composable
fun EqualizerControls(content: HomeContent) {
    val equalizer = content.view.equalizer ?: return
    val switch = content.view.settings.find { it.id == SettingId.GRAPHIC_EQ }
    val isOff = (switch?.value as? SettingValue.Switch)?.on == false
    val note = stringResource(R.string.equalizer_off).takeIf { isOff }
    SettingGroup(
        listOfNotNull(switch),
        content.isCurrent,
        content.controls,
        notes = listOfNotNull(note).associateBy { SettingId.GRAPHIC_EQ }
    )
    ReadingState(equalizer, content)

    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val curve = equalizer.curves.find { it.speakers.key == chosen } ?: equalizer.curves.firstOrNull() ?: return
    SpeakerChoice(equalizer.curves, curve.speakers) { chosen = it.key }
    if (curve.differs) Note(stringResource(R.string.equalizer_differs))
    Bands(equalizer, curve, content)
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.gap), Alignment.CenterVertically) {
        FlattenButton(equalizer, curve, content)
        // Beside the button, so that the bands stay where they are.
        if (content.isCurrent && equalizer.isStillRead) Note(stringResource(R.string.music_reading))
    }
}

/** Names the speakers of a curve; a pair and a single speaker may have the same letters. */
private val EqualizerSpeakerChoice.key
    get() = when (this) {
        EqualizerSpeakerChoice.All -> "all"
        is EqualizerSpeakerChoice.Pair -> "pair $group"
        is EqualizerSpeakerChoice.Single -> "single $channel"
    }

/** The curves, or whether they can be set now. */
private val EqualizerView.isStillRead
    get() = state == CurvesState.NOT_READ || state == CurvesState.READING || block == BlockReason.NOT_READ_YET

private fun EqualizerView.takesChanges(content: HomeContent) =
    content.isCurrent && block == null && state == CurvesState.READ

@Composable
private fun ReadingState(equalizer: EqualizerView, content: HomeContent) {
    if (!content.isCurrent) return
    if (equalizer.state == CurvesState.FAILED) {
        Note(stringResource(R.string.equalizer_unread))
        TextButton(content.controls::readEqualizerAgain) { Text(stringResource(R.string.queue_read_again)) }
    } else if (equalizer.curves.isEmpty()) {
        Note(stringResource(R.string.music_reading))
    }
}

@Composable
private fun SpeakerChoice(
    curves: List<EqualizerCurveView>,
    chosen: EqualizerSpeakerChoice,
    choose: (EqualizerSpeakerChoice) -> Unit
) {
    val ways = curves.groupBy { it.speakers::class }.values
    ChoiceStrip(
        ways.map { way ->
            val first = way.first().speakers
            val name = when (first) {
                EqualizerSpeakerChoice.All -> R.string.equalizer_all
                is EqualizerSpeakerChoice.Pair -> R.string.equalizer_pairs
                is EqualizerSpeakerChoice.Single -> R.string.equalizer_single
            }
            val isChosen = first::class == chosen::class
            Choice(listOf(stringResource(name)), isChosen, isEnabled = true) { if (!isChosen) choose(first) }
        }
    )
    val alike = curves.map { it.speakers }.filter { it::class == chosen::class }
    if (chosen == EqualizerSpeakerChoice.All) return
    ChoiceGrid(
        alike.map { speakers ->
            Choice(listOf(speakersName(speakers)), speakers == chosen, isEnabled = true) { choose(speakers) }
        }
    )
}

@Composable
private fun speakersName(speakers: EqualizerSpeakerChoice): String = when (speakers) {
    EqualizerSpeakerChoice.All -> stringResource(R.string.equalizer_all_speakers)
    is EqualizerSpeakerChoice.Pair -> speakerGroupName(speakers.group)
    is EqualizerSpeakerChoice.Single -> speakerName(speakers.channel)
}

@Composable
private fun Bands(equalizer: EqualizerView, curve: EqualizerCurveView, content: HomeContent) = Row(
    Modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainerHigh)
        .padding(horizontal = 10.dp - BAND_GAP / 2, vertical = 10.dp)
) {
    val isEnabled = equalizer.takesChanges(content)
    curve.bands.zip(equalizer.bandHertz).forEachIndexed { index, (tenths, hertz) ->
        val finger = rememberFingerValue(tenths, isEnabled, equalizer.reading, curve.speakers)
        val band = Band(
            hertz.toInt(),
            finger.wanted ?: tenths,
            equalizer.minimum..equalizer.maximum,
            equalizer.step,
            // The page greys all of it while it waits for the receiver.
            isGreyed = !isEnabled && content.isCurrent
        )
        val send = { value: Int, answered: (Boolean) -> Unit ->
            content.controls.setEqualizerBand(equalizer.reading, curve.speakers, index, value, answered)
        }
        val moves = BandMoves(finger::hold, letGo = { finger.letGo(tenths, send) }, finger::drop) {
            finger.ask(it, tenths, send)
        }
        BandColumn(band, moves.takeIf { isEnabled }, finger, Modifier.weight(1f))
    }
}

/** One band of a curve, with values in tenths of a decibel. */
private class Band(val hertz: Int, val value: Int, val range: IntRange, val step: Int, val isGreyed: Boolean) {
    private val span = (range.last - range.first).toFloat()

    /** How many values lie between the ends. */
    val stepsBetween = (range.last - range.first) / step - 1

    /** Where [value] stands, from 0 at the top to 1. */
    fun place(value: Int) = ((range.last - value) / span).coerceIn(0f, 1f)

    fun valueAt(place: Float): Int = nearest(range.last - place.coerceIn(0f, 1f) * span)

    fun nearest(value: Float): Int = ((value / step).roundToInt() * step).coerceIn(range)
}

private class BandMoves(val hold: (Int) -> Unit, val letGo: () -> Unit, val drop: () -> Unit, val set: (Int) -> Unit)

/**
 * Nine of them stand side by side and are narrower than a finger, so all of the column takes it.
 * [moves] is `null` while nothing can be changed; another [gesture] ends a move that is under way.
 */
@Composable
private fun BandColumn(band: Band, moves: BandMoves?, gesture: Any, modifier: Modifier) {
    val now by rememberUpdatedState(band)
    val current by rememberUpdatedState(moves)
    var bar by remember { mutableStateOf(Rect.Zero) }
    fun valueAt(position: Offset) = now.valueAt((position.y - bar.top) / bar.height)

    val colours = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val name = stringResource(R.string.hertz, band.hertz)
    val number = bandText(band.value)
    val spoken = stringResource(R.string.decibels, number)
    Column(
        modifier
            .greyedUnless(!band.isGreyed)
            .pointerInput(gesture, moves != null) {
                if (moves != null) detectTapGestures { current?.set(valueAt(it)) }
            }
            .pointerInput(gesture, moves != null) {
                if (moves == null) return@pointerInput
                detectVerticalDragGestures(
                    onDragEnd = { current?.letGo() },
                    onDragCancel = { current?.drop() }
                ) { change, _ ->
                    change.consume()
                    current?.hold(valueAt(change.position))
                }
            }
            .clearAndSetSemantics {
                contentDescription = name
                stateDescription = spoken
                val ends = band.range.first.toFloat()..band.range.last.toFloat()
                progressBarRangeInfo = ProgressBarRangeInfo(band.value.toFloat(), ends, band.stepsBetween)
                if (moves == null) {
                    disabled()
                } else {
                    setProgress {
                        moves.set(band.nearest(it))
                        true
                    }
                }
            },
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        FittingText(
            number,
            type.labelLarge.withTabularDigits,
            Modifier.fillMaxWidth().padding(horizontal = NUMBER_MARGIN),
            colours.primary,
            textAlign = TextAlign.Center
        )
        Box(
            Modifier
                // The numbers need the room between the bands, too.
                .padding(horizontal = BAND_GAP / 2, vertical = Spacing.gap)
                .fillMaxWidth()
                .height(bandHeight())
                .onPlaced { bar = it.boundsInParent() }
                .clip(Shapes.choice)
                .background(colours.surfaceContainerHighest)
                .drawBehind { drawBand(band, colours.secondaryContainer, colours.primary) }
        )
        FittingText(
            hertzText(band.hertz),
            type.labelMedium,
            Modifier.fillMaxWidth().padding(horizontal = NUMBER_MARGIN),
            colours.onSurfaceVariant,
            textAlign = TextAlign.Center
        )
    }
}

/**
 * The whole page has room on most phones that way: a finger that scrolls it over the bands would
 * move one of them.
 */
@Composable
private fun bandHeight(): Dp =
    (LocalWindowInfo.current.containerDpSize.height - AROUND_THE_BANDS).coerceIn(LOWEST_BAND, HIGHEST_BAND)

/** Filled between 0 and the value, which a line marks. */
private fun DrawScope.drawBand(band: Band, filled: Color, mark: Color) {
    val line = MARK_HEIGHT.toPx()
    fun centre(value: Int) = line / 2 + band.place(value) * (size.height - line)
    val zero = centre(0)
    val value = centre(band.value)
    drawRect(filled, Offset(0f, minOf(zero, value)), Size(size.width, abs(value - zero)))
    drawRect(mark, Offset(0f, value - line / 2), Size(size.width, line))
}

/** In decibels, with a sign and only the decimal place it needs. */
@Composable
private fun bandText(tenths: Int): String {
    val step = if (tenths % TENTHS == 0) 1f else 1f / TENTHS
    val number = writtenNumber(tenths.toFloat() / TENTHS, step, LocalConfiguration.current.locales[0])
    return if (tenths > 0) "+$number" else number
}

private fun hertzText(hertz: Int) = if (hertz < KILOHERTZ) "$hertz" else "${hertz / KILOHERTZ}$THOUSANDS"

@Composable
private fun FlattenButton(equalizer: EqualizerView, curve: EqualizerCurveView, content: HomeContent) {
    val isEnabled = equalizer.takesChanges(content)
    // Asked for these curves only.
    var isAsking by remember(isEnabled, equalizer.reading, curve.speakers) { mutableStateOf(false) }
    val isFlat = !curve.differs && curve.bands.all { it == 0 }
    TextButton({ isAsking = true }, enabled = isEnabled && !isFlat) { Text(stringResource(R.string.equalizer_flatten)) }
    if (!isAsking) return
    val question = Question(
        stringResource(R.string.equalizer_flatten_question),
        speakersName(curve.speakers),
        stringResource(R.string.equalizer_flatten_yes)
    )
    QuestionDialog(question, close = { isAsking = false }) {
        content.controls.flattenEqualizer(equalizer.reading, curve.speakers)
    }
}
