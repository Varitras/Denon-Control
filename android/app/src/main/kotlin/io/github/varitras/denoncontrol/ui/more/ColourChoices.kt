package io.github.varitras.denoncontrol.ui.more

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Wallpaper
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Background
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.parts.NAME_LINES
import io.github.varitras.denoncontrol.ui.parts.NAME_MARGIN
import io.github.varitras.denoncontrol.ui.parts.evenColumns
import io.github.varitras.denoncontrol.ui.parts.mostBeside
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.chosenAccent
import io.github.varitras.denoncontrol.ui.theme.coloursOf

private const val MOST_ACCENTS_BESIDE = 5
private val DOT = 52.dp
private val CHOSEN_EDGE = 3.dp

/** Between a chosen dot and the ring around it. */
private val RING_GAP = 3.dp

private val PREVIEW_HEIGHT = 96.dp
private val PREVIEW_GAP = 5.dp
private val PREVIEW_TILE = RoundedCornerShape(6.dp)
private val PREVIEW_VOLUME = 14.dp
private const val PREVIEW_VOLUME_SHARE = 0.6f

@get:StringRes
private val AccentSource.label: Int get() = when (this) {
    AccentSource.Blue -> R.string.accent_blue
    AccentSource.Turquoise -> R.string.accent_turquoise
    AccentSource.Green -> R.string.accent_green
    AccentSource.Olive -> R.string.accent_olive
    AccentSource.Amber -> R.string.accent_amber
    AccentSource.Red -> R.string.accent_red
    AccentSource.Pink -> R.string.accent_pink
    AccentSource.Violet -> R.string.accent_violet
    AccentSource.Wallpaper -> R.string.accent_wallpaper
}

@StringRes
private fun Background.label(isDark: Boolean): Int = when (this) {
    Background.BlueGrey -> R.string.background_blue_grey
    Background.Neutral -> R.string.background_neutral
    Background.Tinted -> R.string.background_tinted
    Background.Plain -> if (isDark) R.string.background_black else R.string.background_white
}

/** The accents as dots, each as it looks on [background]. */
@Composable
fun AccentChoice(chosen: AccentSource, background: Background, choose: (AccentSource) -> Unit) = Box(
    Modifier
        .fillMaxWidth()
        .clip(Shapes.tile)
        .background(MaterialTheme.colorScheme.surfaceContainer)
        .padding(Spacing.gap)
) {
    val names = AccentSource.entries.map { stringResource(it.label) }
    PictureGrid(names, AccentSource.entries.indexOf(chosen), MOST_ACCENTS_BESIDE, {
        choose(AccentSource.entries[it])
    }) {
        AccentDot(AccentSource.entries[it], background, AccentSource.entries[it] == chosen)
    }
}

@Composable
private fun AccentDot(source: AccentSource, background: Background, isChosen: Boolean) {
    val colours = MaterialTheme.colorScheme
    val accent = chosenAccent(source, background, isSystemInDarkTheme())
    // That of the wallpaper is not known by its name, so it shows where it comes from.
    val isOutside = source == AccentSource.Wallpaper && !isChosen
    val ring = if (isChosen) Modifier.border(CHOSEN_EDGE, colours.onSurface, CircleShape) else Modifier
    Box(
        Modifier
            .size(DOT)
            .then(ring)
            .padding(CHOSEN_EDGE + RING_GAP)
            .clip(CircleShape)
            .background(if (isOutside) colours.surfaceContainerHighest else accent.primary),
        Alignment.Center
    ) {
        if (isChosen) Icon(Icons.Rounded.Check, null, tint = accent.onPrimary)
        if (isOutside) Icon(Icons.Rounded.Wallpaper, null, tint = colours.onSurfaceVariant)
    }
}

/** The backgrounds as small pages in the accent chosen. */
@Composable
fun BackgroundChoice(accent: AccentSource, chosen: Background, choose: (Background) -> Unit) {
    val isDark = isSystemInDarkTheme()
    val names = Background.entries.map { stringResource(it.label(isDark)) }
    PictureGrid(names, Background.entries.indexOf(chosen), names.size, { choose(Background.entries[it]) }) {
        val background = Background.entries[it]
        val own = chosenAccent(accent, background, isDark)
        val colours = remember(own, background, isDark) { coloursOf(own, background, coverHue = null, isDark) }
        BackgroundPreview(colours, background == chosen)
    }
}

@Composable
private fun BackgroundPreview(colours: ColorScheme, isChosen: Boolean) {
    val edge = if (isChosen) {
        Modifier.border(CHOSEN_EDGE, MaterialTheme.colorScheme.primary, Shapes.tile)
    } else {
        Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, Shapes.tile)
    }
    Column(
        Modifier
            .fillMaxWidth()
            .height(PREVIEW_HEIGHT)
            .clip(Shapes.tile)
            .background(colours.surface)
            .then(edge)
            .padding(PREVIEW_GAP * 2),
        Arrangement.spacedBy(PREVIEW_GAP)
    ) {
        Row(Modifier.weight(1f), Arrangement.spacedBy(PREVIEW_GAP)) {
            repeat(2) {
                Box(Modifier.weight(1f).fillMaxHeight().clip(PREVIEW_TILE).background(colours.surfaceContainer))
            }
        }
        Box(
            Modifier
                .fillMaxWidth()
                .height(PREVIEW_VOLUME)
                .clip(PREVIEW_TILE)
                .background(colours.surfaceContainerHighest)
        ) { Box(Modifier.fillMaxWidth(PREVIEW_VOLUME_SHARE).fillMaxHeight().background(colours.primary)) }
    }
}

/** Pictures to choose one from with their [names] below, as many beside each other as the names have room for. */
@Composable
private fun PictureGrid(
    names: List<String>,
    chosen: Int,
    most: Int,
    choose: (Int) -> Unit,
    gap: Dp = Spacing.gap,
    picture: @Composable (Int) -> Unit
) = BoxWithConstraints {
    val style = MaterialTheme.typography.labelMedium
    val columns = mostBeside(names, maxWidth, evenColumns(names.size, most), style, gap)
    Column(Modifier.selectableGroup(), Arrangement.spacedBy(gap)) {
        names.indices.chunked(columns).forEach { row ->
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(gap)) {
                row.forEach { index ->
                    val isChosen = index == chosen
                    Column(
                        Modifier
                            .weight(1f)
                            .clip(Shapes.tile)
                            .selectable(isChosen, role = Role.RadioButton) { choose(index) }
                            .padding(horizontal = NAME_MARGIN, vertical = NAME_MARGIN),
                        Arrangement.spacedBy(4.dp),
                        Alignment.CenterHorizontally
                    ) {
                        picture(index)
                        val colours = MaterialTheme.colorScheme
                        val colour = if (isChosen) colours.onSurface else colours.onSurfaceVariant
                        FittingText(names[index], style, Modifier, colour, NAME_LINES, TextAlign.Center)
                    }
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}
