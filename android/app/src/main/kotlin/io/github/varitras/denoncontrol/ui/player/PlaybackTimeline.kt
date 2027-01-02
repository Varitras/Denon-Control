package io.github.varitras.denoncontrol.ui.player

import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.PlaybackProgress
import io.github.varitras.denoncontrol.ui.home.playbackPosition
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits
import kotlin.math.roundToLong

private const val SECOND = 1_000L
private const val MINUTE = 60L

/** Milliseconds a screen reader jumps at a time. */
private const val JUMP_STEP = 10 * SECOND

private val KNOB_RADIUS = 10.dp

/** What the finger finds above and below bar and times, together at least as high as it needs. */
private val REACH = 14.dp

/**
 * How far the title is, with a knob to jump where the receiver takes that. Nothing for a station,
 * which has neither beginning nor end.
 */
@Composable
internal fun PlaybackTimeline(content: HomeContent, playing: PlayingView) {
    val duration = playing.durationMs?.toLong()?.takeIf { it > 0 } ?: return
    val told by playbackPosition(content, playing)
    val position = told.coerceIn(0, duration)
    if (playing.canSeek && content.isPlayingCurrent) {
        val titleNumber = playing.titleNumber
        return SeekBar(position, duration, titleNumber) { content.controls.seek(titleNumber, it) }
    }
    val spoken = stringResource(R.string.position_of, timeText(position), timeText(duration))
    BarAndTimes(
        position,
        duration,
        hasKnob = false,
        Modifier.semantics(mergeDescendants = true) { stateDescription = spoken }
    )
}

/** Sends the place chosen in the title called [titleNumber] when the finger lets go; the next title drops it. */
@Composable
private fun SeekBar(position: Long, duration: Long, titleNumber: ULong, seek: (Long) -> Unit) {
    var dragged by remember(titleNumber) { mutableStateOf<Long?>(null) }
    val currentDuration by rememberUpdatedState(duration)
    val currentSeek by rememberUpdatedState(seek)
    val shown = (dragged ?: position).coerceIn(0, duration)
    BarAndTimes(
        shown,
        duration,
        hasKnob = true,
        Modifier
            .reachingOver()
            .seekSemantics(shown, duration, seek)
            .pointerInput(titleNumber) { detectTapGestures { currentSeek(placeAt(it, currentDuration)) } }
            .pointerInput(titleNumber) {
                detectHorizontalDragGestures(
                    onDragStart = { dragged = placeAt(it, currentDuration) },
                    onDragEnd = {
                        dragged?.let(currentSeek)
                        dragged = null
                    },
                    onDragCancel = { dragged = null }
                ) { change, _ ->
                    change.consume()
                    dragged = placeAt(change.position, currentDuration)
                }
            }
            .padding(vertical = REACH)
    )
}

private fun PointerInputScope.placeAt(finger: Offset, duration: Long): Long =
    (duration * (finger.x / size.width).coerceIn(0f, 1f)).toLong()

/** Else everything around would move whenever the knob comes, which is a moment after the title. */
private fun Modifier.reachingOver() = layout { measurable, constraints ->
    val reach = REACH.roundToPx()
    val placeable = measurable.measure(constraints.offset(vertical = 2 * reach))
    layout(placeable.width, placeable.height - 2 * reach) { placeable.place(0, -reach) }
}

@Composable
private fun Modifier.seekSemantics(position: Long, duration: Long, seek: (Long) -> Unit): Modifier {
    val name = stringResource(R.string.position)
    val spoken = stringResource(R.string.position_of, timeText(position), timeText(duration))
    val steps = (duration / JUMP_STEP - 1).coerceAtLeast(1).toInt()
    return clearAndSetSemantics {
        contentDescription = name
        stateDescription = spoken
        progressBarRangeInfo = ProgressBarRangeInfo(position.toFloat(), 0f..duration.toFloat(), steps)
        setProgress { wanted ->
            seek(steppedTo(wanted, position).coerceIn(0, duration))
            true
        }
    }
}

/** Android divides the title evenly, which is not quite [JUMP_STEP] at a time. */
private fun steppedTo(wanted: Float, position: Long): Long {
    val steps = ((wanted - position) / JUMP_STEP).roundToLong()
    return if (steps == 0L) wanted.toLong() else position + steps * JUMP_STEP
}

@Composable
private fun BarAndTimes(position: Long, duration: Long, hasKnob: Boolean, modifier: Modifier) = Column(modifier) {
    val part = position.toFloat() / duration
    val colour = MaterialTheme.colorScheme.primary
    Box(
        Modifier.drawWithContent {
            drawContent()
            if (hasKnob) drawCircle(colour, KNOB_RADIUS.toPx(), Offset(size.width * part, size.height / 2))
        }
    ) { PlaybackProgress { part } }
    Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.SpaceBetween) {
        val style = MaterialTheme.typography.labelMedium.withTabularDigits
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        Text(timeText(position), color = quiet, style = style)
        Text(timeText(duration), color = quiet, style = style)
    }
}

/** Minutes and seconds, also beyond an hour. */
internal fun timeText(milliseconds: Long): String {
    val seconds = milliseconds / SECOND
    return "${seconds / MINUTE}:${(seconds % MINUTE).toString().padStart(2, '0')}"
}
