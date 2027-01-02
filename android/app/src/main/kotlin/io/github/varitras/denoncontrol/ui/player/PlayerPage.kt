package io.github.varitras.denoncontrol.ui.player

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.StarOutline
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.RepeatMode
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.ui.home.CoverPicture
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.PlaybackProgress
import io.github.varitras.denoncontrol.ui.home.byLine
import io.github.varitras.denoncontrol.ui.home.playOrPause
import io.github.varitras.denoncontrol.ui.home.playbackPosition
import io.github.varitras.denoncontrol.ui.home.soundLine
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits

private const val OUTDATED_ALPHA = 0.5f
private val MAIN_BUTTON = 88.dp
private val SKIP_BUTTON = 64.dp

/** Whether the queue is open above the player, and how that changes. */
class QueueOpening(val isOpen: Boolean, val open: () -> Unit, val close: () -> Unit)

/** Beside each other on a turned phone. */
private const val COVER_SHARE = 0.42f

/** Else the buttons would not fit beside the cover. */
private val LEAST_BESIDE = 480.dp

/** Smaller it would be no more than a dot above the title. */
private val SMALLEST_COVER = 64.dp

/**
 * What plays, over the whole screen; beside the library there is nothing to [close], and the way
 * there is not needed. [saveStation] makes a station a favourite, `null` while that is
 * under way; [state] says where the connection stands, if there is anything to say.
 */
@Composable
fun PlayerPage(
    content: HomeContent,
    close: (() -> Unit)?,
    saveStation: (() -> Unit)?,
    queue: QueueOpening,
    modifier: Modifier = Modifier,
    state: @Composable () -> Unit
) {
    val playing = content.view.playing ?: return
    Column(modifier.fillMaxSize()) {
        Header(content, playing, close, queue.open)
        Box(Modifier.padding(horizontal = Spacing.page)) { state() }
        BoxWithConstraints(
            Modifier
                .weight(1f)
                .padding(horizontal = Spacing.section)
                .alpha(if (content.isPlayingCurrent) 1f else OUTDATED_ALPHA)
        ) {
            val isWide = maxWidth > maxHeight && maxWidth >= LEAST_BESIDE
            val controls = @Composable { Controls(content, playing, saveStation) }
            if (isWide) BesideCover(content, controls) else BelowCover(content, maxHeight, controls)
        }
    }
    if (queue.isOpen) QueueSheet(content, playing, queue.close)
}

@Composable
private fun Header(content: HomeContent, playing: PlayingView, close: (() -> Unit)?, openQueue: () -> Unit) = Row(
    // The pictures of the buttons, not their edges, stand in line with what is below.
    Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = Spacing.gap),
    verticalAlignment = Alignment.CenterVertically
) {
    val hasQueue = playing.queueTotal > 0u
    when {
        close != null ->
            IconButton(close) {
                Icon(Icons.Rounded.KeyboardArrowDown, stringResource(R.string.player_close), LARGE_ICON)
            }

        // Keeps the source in the middle.
        hasQueue -> Spacer(Modifier.size(Sizes.touch))
    }
    val source = content.view.main.source?.let { sourceName(it) }
    val names = listOfNotNull(source, playing.service).distinct()
    val style = MaterialTheme.typography.titleMedium
    Row(
        Modifier
            .weight(1f)
            .heightIn(min = Sizes.touch)
            .clip(Shapes.button)
            .clickable(onClickLabel = stringResource(R.string.source_choose), role = Role.Button) {
                content.open(HomeSheet.Sources(ZoneId.MAIN))
            }
            .padding(horizontal = Spacing.gap),
        Arrangement.Center,
        Alignment.CenterVertically
    ) {
        FittingText(
            listOf(names.joinToString(" · "), names.lastOrNull().orEmpty()),
            style,
            Modifier.weight(1f, fill = false),
            textAlign = TextAlign.Center
        )
        Icon(Icons.Rounded.ArrowDropDown, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (close != null) {
        IconButton(content.navigation.openLibrary) {
            Icon(Icons.Rounded.LibraryMusic, stringResource(R.string.library))
        }
    }
    if (!hasQueue) return@Row
    IconButton(openQueue) { Icon(Icons.AutoMirrored.Rounded.QueueMusic, stringResource(R.string.queue)) }
}

private val LARGE_ICON = Modifier.size(32.dp)

/** The cover has what the controls leave of the [height]; where that is nothing, the page scrolls. */
@Composable
private fun BelowCover(content: HomeContent, height: Dp, controls: @Composable () -> Unit) = Column(
    Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = height),
    horizontalAlignment = Alignment.CenterHorizontally
) {
    BoxWithConstraints(Modifier.weight(1f).padding(vertical = Spacing.page), Alignment.Center) {
        if (maxHeight >= SMALLEST_COVER) Cover(content, Modifier.aspectRatio(1f))
    }
    controls()
    Spacer(Modifier.height(Spacing.section * 2))
}

@Composable
private fun BesideCover(content: HomeContent, controls: @Composable () -> Unit) = Row(
    Modifier.fillMaxSize().padding(bottom = Spacing.page),
    Arrangement.spacedBy(Spacing.section),
    Alignment.CenterVertically
) {
    Box(Modifier.weight(COVER_SHARE).fillMaxHeight(), Alignment.Center) {
        Cover(content, Modifier.aspectRatio(1f))
    }
    Column(Modifier.weight(1 - COVER_SHARE).verticalScroll(rememberScrollState())) { controls() }
}

@Composable
private fun Cover(content: HomeContent, modifier: Modifier) =
    CoverPicture(content, modifier.clip(Shapes.tile), icon = 120.dp)

@Composable
private fun Controls(content: HomeContent, playing: PlayingView, saveStation: (() -> Unit)?) = Column(
    Modifier.fillMaxWidth().widthIn(max = Spacing.pageWidth),
    Arrangement.spacedBy(Spacing.page)
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            val colours = MaterialTheme.colorScheme
            FittingText(playing.heading.orEmpty(), MaterialTheme.typography.headlineLarge, maxLines = 2)
            FittingText(
                byLine(content, playing),
                MaterialTheme.typography.bodyLarge,
                colour = colours.onSurfaceVariant,
                maxLines = 2
            )
            FittingText(soundLine(content), MaterialTheme.typography.titleMedium, colour = colours.primary)
        }
        // Only a station can become a favourite, and only a station has no next title.
        if (!playing.canSkip) {
            IconButton({ saveStation?.invoke() }, enabled = content.isCurrent && saveStation != null) {
                Icon(Icons.Rounded.StarOutline, stringResource(R.string.music_save_station), LARGE_ICON)
            }
        }
    }
    Progress(content, playing)
    Buttons(content, playing)
}

/** Nothing for a station, which has neither beginning nor end. */
@Composable
private fun Progress(content: HomeContent, playing: PlayingView) {
    val duration = playing.durationMs?.toLong()?.takeIf { it > 0 } ?: return
    val position by playbackPosition(content, playing)
    val shown = position.coerceIn(0, duration)
    val spoken = stringResource(R.string.position_of, timeText(shown), timeText(duration))
    Column(Modifier.semantics(mergeDescendants = true) { stateDescription = spoken }) {
        PlaybackProgress { shown.toFloat() / duration }
        Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.SpaceBetween) {
            val style = MaterialTheme.typography.labelMedium.withTabularDigits
            val quiet = MaterialTheme.colorScheme.onSurfaceVariant
            Text(timeText(shown), color = quiet, style = style)
            Text(timeText(duration), color = quiet, style = style)
        }
    }
}

private const val SECOND = 1_000L
private const val MINUTE = 60L

/** Minutes and seconds, also beyond an hour. */
internal fun timeText(milliseconds: Long): String {
    val seconds = milliseconds / SECOND
    return "${seconds / MINUTE}:${(seconds % MINUTE).toString().padStart(2, '0')}"
}

/** A station has nothing to skip, shuffle or repeat. */
@Composable
private fun Buttons(content: HomeContent, playing: PlayingView) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    // The three in the middle give way on a narrow phone; the outer two are as small as can be.
    val part = ((maxWidth - Sizes.touch * 2) / (MAIN_BUTTON + SKIP_BUTTON * 2)).coerceIn(SMALLEST_PART, 1f)
    Row(
        Modifier.fillMaxWidth(),
        if (playing.canSkip) Arrangement.SpaceBetween else Arrangement.Center,
        Alignment.CenterVertically
    ) { PlayerButtons(content, playing, part) }
}

private const val SMALLEST_PART = 0.75f

/** [part] of their usual size. */
@Composable
private fun PlayerButtons(content: HomeContent, playing: PlayingView, part: Float) {
    val controls = content.controls
    val (icon, label, task) = playOrPause(playing)

    @Composable
    fun Skip(icon: ImageVector, label: Int, task: PlaybackTask) = FilledTonalIconButton({
        controls.playback(task)
    }, Modifier.size(SKIP_BUTTON * part), content.isCurrent, CircleShape) {
        Icon(icon, stringResource(label), LARGE_ICON)
    }

    if (playing.canSkip) {
        ShuffleButton(playing.shuffle, content)
        Skip(Icons.Rounded.SkipPrevious, R.string.previous, PlaybackTask.Previous)
    }
    FilledIconButton({
        controls.playback(task)
    }, Modifier.size(MAIN_BUTTON * part), content.isCurrent, Shapes.mainButton) {
        Icon(icon, stringResource(label), Modifier.size(40.dp))
    }
    if (playing.canSkip) {
        Skip(Icons.Rounded.SkipNext, R.string.next, PlaybackTask.Next)
        RepeatButton(playing.repeat, content)
    }
}

@Composable
private fun ShuffleButton(isOn: Boolean?, content: HomeContent) = IconToggleButton(
    isOn == true,
    { content.controls.playback(PlaybackTask.Shuffle(it)) },
    enabled = content.isCurrent && isOn != null,
    colors = IconButtonDefaults.iconToggleButtonColors(contentColor = MaterialTheme.colorScheme.onSurfaceVariant)
) { Icon(Icons.Rounded.Shuffle, stringResource(R.string.shuffle)) }

/** Off, then the whole queue, then this title. */
private fun RepeatMode.next() = when (this) {
    RepeatMode.OFF -> RepeatMode.ALL
    RepeatMode.ALL -> RepeatMode.ONE
    RepeatMode.ONE -> RepeatMode.OFF
}

@Composable
private fun RepeatButton(mode: RepeatMode?, content: HomeContent) {
    val state = when (mode) {
        null -> stringResource(R.string.value_unknown)
        RepeatMode.OFF -> stringResource(R.string.off)
        RepeatMode.ALL -> stringResource(R.string.repeat_all)
        RepeatMode.ONE -> stringResource(R.string.repeat_one)
    }
    IconButton(
        { mode?.let { content.controls.playback(PlaybackTask.Repeat(it.next())) } },
        Modifier.semantics { stateDescription = state },
        enabled = content.isCurrent && mode != null
    ) {
        val icon = if (mode == RepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat
        val isOn = mode == RepeatMode.ALL || mode == RepeatMode.ONE
        val colours = MaterialTheme.colorScheme
        Icon(icon, stringResource(R.string.repeat), tint = if (isOn) colours.primary else colours.onSurfaceVariant)
    }
}
