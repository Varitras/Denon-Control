package io.github.varitras.denoncontrol.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

/** The whole width of the bar in decibels, 0 to 98 on the receiver's display. */
private const val SCALE_LENGTH = 98f
private const val GLIDE_MILLISECONDS = 200
private const val UNAVAILABLE_ALPHA = 0.5f

/** What the volume bar can ask for. */
class VolumeActions(
    val startDrag: () -> Unit,
    /** By how many decibels the finger moved. */
    val drag: (Float) -> Unit,
    val endDrag: () -> Unit,
    /** To this many decibels, for a screen reader. */
    val set: (Float) -> Unit,
    val setMuted: (Boolean) -> Unit,
    val allowLoud: () -> Unit
)

@Composable
fun VolumeBar(volume: VolumeState, actions: VolumeActions, modifier: Modifier = Modifier) {
    Column(modifier.alpha(if (volume.canSet) 1f else UNAVAILABLE_ALPHA)) {
        if (volume.offersLoud) LoudOffer(actions.allowLoud)
        Row(
            Modifier.fillMaxWidth().height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(Spacing.gap)
        ) {
            Slider(volume, actions, Modifier.weight(1f))
            MuteButton(volume, actions.setMuted)
        }
    }
}

@Composable
private fun LoudOffer(allow: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.loud_reason),
            Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        TextButton(allow) { Text(stringResource(R.string.loud_allow)) }
    }
}

/** Moves with the finger by the way it went, so touching it changes nothing. */
@Composable
private fun Slider(volume: VolumeState, actions: VolumeActions, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val isMuted = volume.isMuted == true
    val filled = if (isMuted) colours.outline else colours.primary
    val onFilled = if (isMuted) colours.surface else colours.onPrimary
    val part = volume.decibels?.let { ((it - volume.minimum) / SCALE_LENGTH).coerceIn(0f, 1f) } ?: 0f
    var isDragging by remember { mutableStateOf(false) }
    val shownPart = glide(part, isAtOnce = isDragging)
    var width by remember { mutableIntStateOf(0) }
    TickPerStep(volume.decibels, isDragging)

    Box(
        modifier
            .fillMaxHeight()
            .heightIn(min = Sizes.control)
            .clip(Shapes.tile)
            .background(colours.surfaceContainerHighest)
            .drawBehind { drawRect(filled, size = Size(size.width * shownPart(), size.height)) }
            .onSizeChanged { width = it.width }
            .volumeSemantics(volume, actions.set)
            .draggable(
                rememberDraggableState { pixels -> if (width > 0) actions.drag(pixels / width * SCALE_LENGTH) },
                Orientation.Horizontal,
                enabled = volume.canSet,
                onDragStarted = {
                    isDragging = true
                    actions.startDrag()
                },
                onDragStopped = {
                    isDragging = false
                    actions.endDrag()
                }
            ),
        Alignment.Center
    ) {
        VolumeLabel(volume, colours.onSurface)
        // The same words once more in the colour for the filled part, cut off where it ends.
        VolumeLabel(
            volume,
            onFilled,
            Modifier.drawWithContent {
                val content = this
                clipRect(right = size.width * shownPart()) { content.drawContent() }
            }
        )
    }
}

@Composable
private fun VolumeLabel(volume: VolumeState, colour: Color, modifier: Modifier = Modifier) {
    val text = volumeText(volume)
    val unknown = stringResource(R.string.value_unknown)
    val main = if (volume.isMuted == true) stringResource(R.string.muted) else text?.main ?: unknown
    Row(
        modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = Spacing.gap),
        horizontalArrangement = Arrangement.spacedBy(Spacing.gap),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(
            main,
            Modifier.weight(1f),
            color = colour,
            maxLines = 1,
            style = MaterialTheme.typography.headlineMedium.withTabularDigits
        )
        Text(
            text?.other.orEmpty(),
            color = colour,
            maxLines = 1,
            style = MaterialTheme.typography.titleMedium.withTabularDigits
        )
    }
}

@Composable
private fun Modifier.volumeSemantics(volume: VolumeState, set: (Float) -> Unit): Modifier {
    val name = stringResource(R.string.volume)
    val text = volumeText(volume)
    val value = text?.let { "${it.main}, ${it.other}" } ?: stringResource(R.string.volume_unknown)
    val range = volume.minimum..volume.minimum + SCALE_LENGTH
    return clearAndSetSemantics {
        contentDescription = name
        stateDescription = value
        volume.decibels?.let { progressBarRangeInfo = ProgressBarRangeInfo(it, range) }
        if (volume.canSet) {
            setProgress {
                set(it)
                true
            }
        } else {
            disabled()
        }
    }
}

@Composable
private fun MuteButton(volume: VolumeState, setMuted: (Boolean) -> Unit) {
    val colours = MaterialTheme.colorScheme
    val isMuted = volume.isMuted == true
    Box(
        Modifier
            .width(56.dp)
            .fillMaxHeight()
            .heightIn(min = Sizes.control)
            .clip(Shapes.tile)
            .background(if (isMuted) colours.primary else colours.surfaceContainerHighest)
            .toggleable(
                isMuted,
                enabled = volume.canSet && volume.isMuted != null,
                role = Role.Switch,
                onValueChange = setMuted
            ),
        Alignment.Center
    ) {
        Icon(
            Icons.AutoMirrored.Rounded.VolumeOff,
            stringResource(R.string.mute),
            tint = if (isMuted) colours.onPrimary else colours.onSurfaceVariant
        )
    }
}

/** Follows the finger [isAtOnce]; any other change takes a moment, so that the eye can follow. */
@Composable
private fun glide(target: Float, isAtOnce: Boolean): () -> Float {
    val shown = remember { Animatable(target) }
    LaunchedEffect(target, isAtOnce) {
        if (isAtOnce) shown.snapTo(target) else shown.animateTo(target, tween(GLIDE_MILLISECONDS))
    }
    return shown::value
}

@Composable
private fun TickPerStep(decibels: Float?, isDragging: Boolean) {
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(decibels) {
        if (isDragging) haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
    }
}
