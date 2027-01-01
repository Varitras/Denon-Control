package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes

private const val NAME_LINES = 2
private const val UNAVAILABLE_ALPHA = 0.5f
private val CHOICE_PADDING = 5.dp
private val CHOICE_GAP = 4.dp

/** One of several to choose from. */
class Choice(
    val names: List<String>,
    val isChosen: Boolean,
    val isEnabled: Boolean,
    /** Greyed by itself, unlike all of them while the tile waits for the receiver. */
    val isAvailable: Boolean = true,
    val icon: ImageVector? = null,
    /** Not one to be chosen itself, but the way to more. */
    val opensMore: Boolean = false,
    val spoken: String = names.first(),
    /** What a tap does, for a screen reader, where it is not choosing. */
    val clickLabel: String? = null,
    val choose: () -> Unit
)

/** Rows of buttons that fill the place they get. */
@Composable
fun Choices(rows: List<List<Choice>>) =
    Column(Modifier.fillMaxSize().padding(CHOICE_PADDING), Arrangement.spacedBy(CHOICE_GAP)) {
        rows.forEach { row ->
            Row(Modifier.fillMaxWidth().weight(1f), Arrangement.spacedBy(CHOICE_GAP)) {
                row.forEach { ChoiceButton(it, Modifier.weight(1f)) }
            }
        }
    }

@Composable
private fun ChoiceButton(choice: Choice, modifier: Modifier) {
    val colours = MaterialTheme.colorScheme
    val full = if (choice.isChosen) colours.onSecondaryContainer else colours.onSurfaceVariant
    val colour = full.copy(alpha = if (choice.isAvailable) 1f else UNAVAILABLE_ALPHA)
    val behind by animateColorAsState(if (choice.isChosen) colours.secondaryContainer else Color.Transparent)
    Column(
        modifier
            .fillMaxHeight()
            .clip(Shapes.choice)
            .background(behind)
            .clickable(choice.isEnabled, choice.clickLabel, onClick = choice.choose)
            .semantics {
                role = if (choice.opensMore) Role.Button else Role.RadioButton
                if (!choice.opensMore) selected = choice.isChosen
            }
            .padding(horizontal = NAME_MARGIN, vertical = 4.dp),
        Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally
    ) {
        choice.icon?.let { Icon(it, null, tint = colour) }
        val type = MaterialTheme.typography
        val style = if (choice.icon == null) type.labelLarge else type.labelMedium
        // A name of one line leaves the second one free, so that all icons stand in line.
        val lines = with(LocalDensity.current) { style.lineHeight.toDp() * NAME_LINES }
        Box(if (choice.icon == null) Modifier else Modifier.height(lines)) {
            FittingText(choice.names, style, Modifier, colour, NAME_LINES, TextAlign.Center, choice.spoken)
        }
    }
}

/** One row of buttons with a background of its own, as high as its names need in the phone's text size. */
@Composable
fun ChoiceStrip(choices: List<Choice>, modifier: Modifier = Modifier) = ChoiceBlock(listOf(choices), modifier)

private val NAME_MARGIN = 2.dp

/** A [ChoiceStrip], or the choices below one another when their names have no room beside each other. */
@Composable
fun ChoiceList(choices: List<Choice>) = BoxWithConstraints {
    val measurer = rememberMeasurer()
    val density = LocalDensity.current
    val style = MaterialTheme.typography.labelLarge
    val beside = (maxWidth - CHOICE_PADDING * 2 - CHOICE_GAP * (choices.size - 1)) / choices.size - NAME_MARGIN * 2
    val names = choices.map { it.names.first() }
    val fits = remember(measurer, density, style, beside, names) {
        val space = Constraints(maxWidth = with(density) { beside.roundToPx() })
        names.all { measurer.fitsWell(it, style, TextRoom(space, NAME_LINES, density)) }
    }
    ChoiceBlock(if (fits) listOf(choices) else choices.map(::listOf))
}

@Composable
private fun ChoiceBlock(rows: List<List<Choice>>, modifier: Modifier = Modifier) {
    val choices = rows.flatten()
    val style = MaterialTheme.typography.labelLarge
    val names = with(LocalDensity.current) { style.lineHeight.toDp() * NAME_LINES }
    val least = if (choices.any { it.icon != null }) Sizes.pictureChoice else Sizes.option
    val icons = if (choices.any { it.icon != null }) ICON_ROOM else 0.dp
    Box(
        modifier
            .fillMaxWidth()
            .height(max(least, names + icons + CHOICE_PADDING * 2 + 8.dp) * rows.size)
            .clip(Shapes.tile)
            .background(MaterialTheme.colorScheme.surfaceContainer)
    ) { Choices(rows) }
}

private val ICON_ROOM = 27.dp
