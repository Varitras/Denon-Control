package io.github.varitras.denoncontrol.ui.home

import android.os.SystemClock
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.receiver.heading
import io.github.varitras.denoncontrol.tiles.TileSize
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.Shown
import io.github.varitras.denoncontrol.ui.parts.formatNames
import io.github.varitras.denoncontrol.ui.parts.readingText
import io.github.varitras.denoncontrol.ui.parts.shownPicture
import io.github.varitras.denoncontrol.ui.parts.sourceIcon
import io.github.varitras.denoncontrol.ui.parts.sourceName
import io.github.varitras.denoncontrol.ui.theme.PictureShade
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.TileType
import kotlinx.coroutines.delay

/** Of the tile's width, so that the title beside the cover has room in any text size. */
private const val LARGEST_COVER = 0.42f

/** About half of the tile on a small phone. */
private val SOUND_LINE = 150.dp
private const val PROGRESS_MILLISECONDS = 500L

@Composable
fun NowPlayingTile(content: HomeContent, size: TileSize) {
    val playing = content.view.playing
    val heading = playing?.heading
    if (content.isWaitingForMusic) return MusicOffer(content, size)
    if (playing == null || heading == null) return WithoutTitle(content, size)
    when {
        size.height >= 4 -> LargeCover(content, playing, heading)
        size.width == 2 -> CoverWithTitle(content, playing, heading)
        size.height == 1 -> PlayingLine(content, playing, heading)
        else -> CoverBesideTitle(content, playing, heading)
    }
}

/** Who and from what, in full and in short. */
@Composable
fun byLine(content: HomeContent, playing: PlayingView): List<String> {
    val source = content.view.main.source?.let { sourceName(it) }
    val station = playing.station.takeIf { playing.title != null }
    val full = listOfNotNull(playing.artist, playing.album ?: station)
    val short = full.take(1).ifEmpty { listOfNotNull(playing.service ?: source) }
    return listOf(full.ifEmpty { short }.joinToString(" · "), short.joinToString()).distinct()
}

/** Format and sample rate, as far as told. */
@Composable
fun soundLine(content: HomeContent): List<String> {
    val signal = content.view.signal
    val formats = if (signal.format is Reading.Value) formatNames(signal.format) else emptyList()
    val rate = (signal.sampleRate as? Reading.Value)?.let { readingText(it) }
    val full = formats.map { listOfNotNull(it, rate).joinToString(" · ") }
    return (full + listOfNotNull(rate)).ifEmpty { listOf("") }
}

/** Gives the cover its way from the tile to the player and back. */
val LocalCoverMotion = compositionLocalOf<@Composable () -> Modifier> { { Modifier } }

/** The cover, or the picture of the source where there is none. */
@Composable
fun CoverPicture(content: HomeContent, modifier: Modifier, icon: Dp) {
    val place = LocalCoverMotion.current().then(modifier)
    val colours = MaterialTheme.colorScheme
    val cover = content.cover
    if (cover == null) {
        Box(place.background(colours.surfaceContainerHighest), Alignment.Center) {
            Icon(sourceIcon(content.view.main.source?.kind), null, Modifier.size(icon), tint = colours.primary)
        }
        return
    }
    val picture = remember(cover) { cover.picture.asImageBitmap() }
    Image(picture, null, place, contentScale = ContentScale.Crop)
}

@Composable
private fun LargeCover(content: HomeContent, playing: PlayingView, heading: String) = Column(Modifier.fillMaxSize()) {
    val colours = MaterialTheme.colorScheme
    CoverPicture(content, Modifier.fillMaxWidth().weight(1f).clip(Shapes.tile), icon = 96.dp)
    Column(
        Modifier.padding(start = 18.dp, end = 18.dp, top = 12.dp, bottom = Spacing.tile),
        Arrangement.spacedBy(10.dp)
    ) {
        Column {
            FittingText(heading, MaterialTheme.typography.headlineMedium, maxLines = 2)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.page), Alignment.CenterVertically) {
                val style = MaterialTheme.typography.bodyLarge
                FittingText(byLine(content, playing), style, Modifier.weight(1f), colours.onSurfaceVariant)
                Box(Modifier.widthIn(max = SOUND_LINE)) {
                    FittingText(soundLine(content), MaterialTheme.typography.titleMedium, colour = colours.primary)
                }
            }
        }
        Progress(content, playing)
        PlaybackButtons(content, playing, height = 52.dp)
    }
}

@Composable
private fun CoverWithTitle(content: HomeContent, playing: PlayingView, heading: String) {
    CoverPicture(content, Modifier.fillMaxSize(), icon = 56.dp)
    Column(Modifier.fillMaxSize(), Arrangement.Bottom) { WordsOnCover(content, playing, heading) }
}

/** Above the words the picture darkens over this height. */
private val SHADE_FADES = 36.dp

@Composable
private fun ColumnScope.WordsOnCover(content: HomeContent, playing: PlayingView, heading: String) {
    val hasCover = content.cover != null
    val colours = MaterialTheme.colorScheme
    // The same in light and dark: the shade behind the words belongs to the picture.
    val fade = Brush.verticalGradient(listOf(Color.Transparent, PictureShade))
    Spacer(
        Modifier.weight(1f, fill = false).fillMaxWidth().height(SHADE_FADES)
            .then(if (hasCover) Modifier.background(fade) else Modifier)
    )
    Column(
        Modifier
            .fillMaxWidth()
            .then(if (hasCover) Modifier.background(PictureShade) else Modifier)
            .padding(start = 14.dp, end = 14.dp, bottom = 14.dp)
    ) {
        val style = MaterialTheme.typography
        FittingText(
            heading,
            style.titleMedium,
            colour = if (hasCover) Color.White else colours.onSurface,
            maxLines = 2
        )
        FittingText(
            byLine(content, playing),
            style.bodyMedium,
            colour = if (hasCover) Color.White else colours.onSurfaceVariant
        )
    }
}

/** Beside one or two lines of text in a tile of one row. */
private val LINE_PICTURE = 76.dp

@Composable
private fun PlayingLine(content: HomeContent, playing: PlayingView, heading: String) = Row(
    Modifier.fillMaxSize().padding(10.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically
) {
    val cover = Modifier.heightIn(max = LINE_PICTURE).fillMaxHeight().aspectRatio(1f, true)
    CoverPicture(content, cover.clip(Shapes.button), icon = 28.dp)
    Column(Modifier.weight(1f)) {
        FittingText(heading, MaterialTheme.typography.titleMedium)
        val by = byLine(content, playing).last()
        val sound = soundLine(content).first()
        val texts = if (sound.isEmpty()) listOf(by) else listOf("$by · $sound", by)
        FittingText(texts, MaterialTheme.typography.bodyMedium, colour = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    val (icon, label, task) = playOrPause(playing)
    IconButton({ content.controls.playback(task) }, enabled = content.isCurrent) {
        Icon(icon, stringResource(label), Modifier.size(30.dp))
    }
}

@Composable
private fun CoverBesideTitle(content: HomeContent, playing: PlayingView, heading: String) =
    BoxWithConstraints(Modifier.fillMaxSize().padding(12.dp)) {
        val cover = minOf(maxHeight, maxWidth * LARGEST_COVER)
        Row(horizontalArrangement = Arrangement.spacedBy(Spacing.page)) {
            CoverPicture(content, Modifier.size(cover).clip(Shapes.button), icon = 64.dp)
            Column(Modifier.weight(1f).fillMaxHeight()) {
                val colours = MaterialTheme.colorScheme
                Column(Modifier.weight(1f)) {
                    // The other two lines need a third of the room each.
                    Box(Modifier.weight(TITLE_SHARE, fill = false)) {
                        FittingText(heading, MaterialTheme.typography.titleLarge, maxLines = 2)
                    }
                    Box(Modifier.weight(1f, fill = false)) {
                        FittingText(
                            byLine(content, playing),
                            MaterialTheme.typography.bodyLarge,
                            colour = colours.onSurfaceVariant
                        )
                    }
                    Box(Modifier.weight(1f, fill = false)) {
                        FittingText(soundLine(content), TileType.row, colour = colours.primary)
                    }
                }
                Progress(content, playing)
                Spacer(Modifier.height(10.dp))
                PlaybackButtons(content, playing, height = Sizes.touch)
            }
        }
    }

private const val TITLE_SHARE = 1.4f

@Composable
private fun Progress(content: HomeContent, playing: PlayingView) {
    val duration = playing.durationMs?.toLong()?.takeIf { it > 0 } ?: return
    val position by playbackPosition(content, playing)
    PlaybackProgress { position.toFloat() / duration }
}

/** A thin line, filled as far as [part] from 0 to 1. */
@Composable
fun PlaybackProgress(part: () -> Float) {
    val colours = MaterialTheme.colorScheme
    Box(
        Modifier
            .fillMaxWidth()
            .height(4.dp)
            .clip(CircleShape)
            .background(colours.surfaceContainerHighest)
            .drawBehind {
                drawRect(colours.primary, size = Size(size.width * part().coerceIn(0f, 1f), size.height))
            }
    )
}

/**
 * Where the title stands, in milliseconds, counted on while it plays; after a jump its target,
 * until the receiver tells it. A new report counts at once, not one picture later.
 */
@Composable
fun playbackPosition(content: HomeContent, playing: PlayingView): State<Long> {
    val target = content.jump?.takeIf { it.titleNumber == playing.titleNumber }?.positionMs
    val isRunning = target == null && playing.state == PlayingState.PLAYING && content.isPlayingCurrent
    val position = remember(target, content.viewAt, playing.positionMs, isRunning) {
        mutableLongStateOf(target ?: positionNow(content, playing))
    }
    LaunchedEffect(position) {
        while (isRunning) {
            delay(PROGRESS_MILLISECONDS)
            position.longValue = positionNow(content, playing)
        }
    }
    return position
}

/** Milliseconds. The receiver tells a position now and then, and in between it goes on by itself. */
private fun positionNow(content: HomeContent, playing: PlayingView): Long {
    val told = playing.positionMs?.toLong() ?: 0
    val isRunning = playing.state == PlayingState.PLAYING && content.isPlayingCurrent
    return if (isRunning) told + SystemClock.elapsedRealtime() - content.viewAt else told
}

/** Picture, name and task of the button in the middle. */
fun playOrPause(playing: PlayingView): Triple<ImageVector, Int, PlaybackTask> =
    if (playing.state == PlayingState.PLAYING) {
        Triple(Icons.Rounded.Pause, R.string.pause, PlaybackTask.Pause)
    } else {
        Triple(Icons.Rounded.PlayArrow, R.string.play, PlaybackTask.Play)
    }

/** A station has no title before or after this one. */
@Composable
private fun PlaybackButtons(content: HomeContent, playing: PlayingView, height: Dp) =
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        val colours = MaterialTheme.colorScheme

        @Composable
        fun Key(icon: ImageVector, label: Int, task: PlaybackTask, share: Float, isMain: Boolean) = Box(
            Modifier
                .weight(share)
                .height(height)
                .clip(Shapes.button)
                .background(if (isMain) colours.primary else colours.surfaceContainerHighest)
                .clickable(content.isCurrent, role = Role.Button) { content.controls.playback(task) },
            Alignment.Center
        ) {
            Icon(icon, stringResource(label), tint = if (isMain) colours.onPrimary else colours.onSurface)
        }

        val (icon, label, task) = playOrPause(playing)
        if (playing.canSkip) {
            Key(Icons.Rounded.SkipPrevious, R.string.previous, PlaybackTask.Previous, share = 1f, isMain = false)
        }
        Key(icon, label, task, share = MAIN_KEY_SHARE, isMain = true)
        if (playing.canSkip) Key(Icons.Rounded.SkipNext, R.string.next, PlaybackTask.Next, share = 1f, isMain = false)
    }

private const val MAIN_KEY_SHARE = 1.4f

/** Leads to the music while HEOS has nothing to play. */
@Composable
private fun MusicOffer(content: HomeContent, size: TileSize) {
    val name = content.view.main.source?.let { sourceName(it) }.orEmpty()
    val colours = MaterialTheme.colorScheme
    val style = MaterialTheme.typography
    if (size.height == 1) {
        return Row(
            Modifier.fillMaxSize().padding(10.dp),
            Arrangement.spacedBy(14.dp),
            Alignment.CenterVertically
        ) {
            Box(
                Modifier
                    .heightIn(max = LINE_PICTURE)
                    .fillMaxHeight()
                    .aspectRatio(1f, true)
                    .clip(Shapes.button)
                    .background(colours.surfaceContainerHighest),
                Alignment.Center
            ) { Icon(Icons.Rounded.LibraryMusic, null, Modifier.size(28.dp), tint = colours.primary) }
            Column(Modifier.weight(1f)) {
                FittingText(stringResource(R.string.music_choose), style.titleMedium)
                FittingText(name, style.bodyMedium, colour = colours.onSurfaceVariant)
            }
        }
    }
    val icon = if (size.height >= 4) 96.dp else 56.dp
    Column(
        Modifier.fillMaxSize().padding(14.dp),
        Arrangement.spacedBy(Spacing.gap, Alignment.CenterVertically),
        Alignment.CenterHorizontally
    ) {
        Icon(Icons.Rounded.LibraryMusic, null, Modifier.size(icon), tint = colours.primary)
        FittingText(
            stringResource(R.string.music_choose),
            if (size.width == 2) style.titleMedium else style.titleLarge,
            maxLines = 2,
            textAlign = TextAlign.Center
        )
        FittingText(name, style.bodyMedium, colour = colours.onSurfaceVariant)
    }
}

// Without a title the signal takes its place: an HDMI source tells no more than that.

private class SignalPart(val name: String, val value: Shown, val details: List<String>)

@Composable
private fun soundPart(content: HomeContent): SignalPart {
    val signal = content.view.signal
    val rate = (signal.sampleRate as? Reading.Value)?.let { readingText(it) }
    val hasChannels = signal.channelsIn is Reading.Value && signal.channelsOut is Reading.Value
    val channels = if (hasChannels) {
        stringResource(R.string.channels_in_and_out, readingText(signal.channelsIn), readingText(signal.channelsOut))
    } else {
        null
    }
    val full = listOfNotNull(rate, channels)
    return SignalPart(
        stringResource(R.string.signal_sound),
        Shown(formatNames(signal.format)),
        listOf(full.joinToString(", "), channels.orEmpty(), rate.orEmpty()).distinct()
    )
}

@Composable
private fun picturePart(content: HomeContent): SignalPart {
    val signal = content.view.signal
    val name = stringResource(R.string.signal_picture)
    if (signal.kind == SignalKind.SOUND_ONLY) {
        return SignalPart(name, shownPicture(signal), listOf(stringResource(R.string.sound_only_source)))
    }
    val told = listOf(signal.hdr, signal.colourDepth, signal.colourSpace)
        .map { if (it.output is Reading.Value) it.output else it.input }
        .filter { it is Reading.Value }
        .map { readingText(it) }
    // The shorter wordings leave out one value after the other from the end.
    val details = told.indices.reversed().map { told.take(it + 1).joinToString(", ") }.ifEmpty { listOf("") }
    return SignalPart(name, shownPicture(signal), details)
}

/** Said once for both when neither arrives. */
@Composable
private fun signalParts(content: HomeContent): List<SignalPart> {
    if (content.view.signal.kind != SignalKind.NOTHING) return listOf(soundPart(content), picturePart(content))
    val value = Shown(stringResource(R.string.value_no_signal))
    return listOf(SignalPart(stringResource(R.string.signal), value, details = listOf("")))
}

@Composable
private fun WithoutTitle(content: HomeContent, size: TileSize) {
    val source = content.view.main.source
    val name = source?.let { sourceName(it) } ?: stringResource(R.string.value_unknown)
    when {
        size.height >= 4 -> LargeSignal(content, name, source?.kind)
        size.width == 2 -> SourceAlone(content, name)
        size.height == 1 -> SourceLine(content, name)
        else -> SignalUnderSource(content, name, source?.kind)
    }
}

@Composable
private fun SourceHeading(content: HomeContent, name: String, kind: SourceKind?) = Row(
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically
) {
    val colours = MaterialTheme.colorScheme
    Box(
        Modifier.size(44.dp).clip(Shapes.button).background(colours.surfaceContainerHighest),
        Alignment.Center
    ) { Icon(sourceIcon(kind), null, tint = colours.primary) }
    Column(Modifier.weight(1f)) {
        FittingText(name, TileType.value)
        val about = when (content.view.signal.kind) {
            SignalKind.PICTURE -> R.string.over_hdmi
            SignalKind.SOUND_ONLY -> R.string.sound_only
            SignalKind.NOTHING, SignalKind.UNKNOWN -> return@Column
        }
        FittingText(stringResource(about), TileType.name, colour = colours.onSurfaceVariant)
    }
}

@Composable
private fun valueColour(value: Shown) =
    if (value.isConverted) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurface

@Composable
private fun LargeSignal(content: HomeContent, name: String, kind: SourceKind?) =
    Column(Modifier.fillMaxSize().padding(18.dp, Spacing.tile)) {
        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
        SourceHeading(content, name, kind)
        Spacer(Modifier.height(Spacing.gap))
        signalParts(content).forEach { part ->
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Column(Modifier.weight(1f).fillMaxWidth(), Arrangement.Center) {
                FittingText(part.name, MaterialTheme.typography.titleMedium, colour = quiet)
                val value = part.value
                FittingText(value.texts, TileType.large, colour = valueColour(value), spoken = value.spoken)
                FittingText(part.details, MaterialTheme.typography.bodyLarge, colour = quiet)
            }
        }
    }

@Composable
private fun SignalUnderSource(content: HomeContent, name: String, kind: SourceKind?) =
    Column(Modifier.fillMaxSize().padding(18.dp, 14.dp)) {
        SourceHeading(content, name, kind)
        Row(Modifier.weight(1f), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            signalParts(content).forEach { part ->
                Column(Modifier.weight(1f)) {
                    val value = part.value
                    FittingText(value.texts, TileType.value, colour = valueColour(value), spoken = value.spoken)
                    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                    FittingText(part.details, TileType.name, colour = quiet, maxLines = 2)
                }
            }
        }
    }

@Composable
private fun SourceAlone(content: HomeContent, name: String) = Column(Modifier.fillMaxSize().padding(14.dp)) {
    val colours = MaterialTheme.colorScheme
    Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
        Icon(sourceIcon(content.view.main.source?.kind), null, Modifier.size(56.dp), tint = colours.primary)
    }
    FittingText(name, MaterialTheme.typography.titleMedium)
    val parts = signalParts(content)
    val sound = parts.first().value.texts.last()
    val texts = parts.drop(1).flatMap { it.value.texts }.map { "$sound, $it" } + sound
    FittingText(texts, MaterialTheme.typography.bodyMedium, colour = colours.onSurfaceVariant)
}

@Composable
private fun SourceLine(content: HomeContent, name: String) = Row(
    Modifier.fillMaxSize().padding(10.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically
) {
    val colours = MaterialTheme.colorScheme
    Box(
        Modifier
            .fillMaxHeight()
            .width(LINE_PICTURE)
            .clip(Shapes.button)
            .background(colours.surfaceContainerHighest),
        Alignment.Center
    ) {
        Icon(sourceIcon(content.view.main.source?.kind), null, Modifier.size(28.dp), tint = colours.primary)
    }
    Column(Modifier.weight(1f)) {
        FittingText(name, MaterialTheme.typography.titleMedium)
        val picture = shownPicture(content.view.signal).texts.first()
        val sounds = soundLine(content).filter { it.isNotEmpty() && content.view.signal.kind != SignalKind.NOTHING }
        val texts = sounds.map { "$picture · $it" } + picture
        FittingText(texts, MaterialTheme.typography.bodyMedium, colour = colours.onSurfaceVariant)
    }
}
