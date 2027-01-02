package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes

internal const val NAME_LINES = 2

/** More would be hard to hit. */
private const val MOST_BESIDE = 6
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

/** Rows of buttons that fill the place they get; a row of less than [columns] leaves room at its end. */
@Composable
fun Choices(rows: List<List<Choice>>, columns: Int = 1) =
    Column(Modifier.fillMaxSize().padding(CHOICE_PADDING), Arrangement.spacedBy(CHOICE_GAP)) {
        rows.forEach { row ->
            Row(Modifier.fillMaxWidth().weight(1f), Arrangement.spacedBy(CHOICE_GAP)) {
                row.forEach { ChoiceButton(it, Modifier.weight(1f)) }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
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

internal val NAME_MARGIN = 2.dp

/** A [ChoiceStrip], or the choices below one another when their names have no room beside each other. */
@Composable
fun ChoiceList(choices: List<Choice>) = BoxWithConstraints {
    val fits = mostBeside(choices.map { it.names.first() }, roomFor(maxWidth), listOf(choices.size)) == choices.size
    ChoiceBlock(if (fits) listOf(choices) else choices.map(::listOf))
}

/** A [ChoiceStrip] of as many rows as the names need to have room beside each other. */
@Composable
fun ChoiceGrid(choices: List<Choice>, modifier: Modifier = Modifier) = BoxWithConstraints(modifier) {
    if (choices.isEmpty()) return@BoxWithConstraints
    val columns = mostBeside(choices.map { it.names.first() }, roomFor(maxWidth), evenColumns(choices.size))
    ChoiceBlock(choices.chunked(columns), columns = columns)
}

/** The most first; of those with as many rows only the one whose last row is the fullest. */
internal fun evenColumns(count: Int, most: Int = MOST_BESIDE): List<Int> =
    (minOf(count, most) downTo 1).map { columns -> ceilDivided(count, ceilDivided(count, columns)) }.distinct()

private fun ceilDivided(count: Int, by: Int) = (count + by - 1) / by

/** What a block [width] wide leaves for its choices. */
private fun roomFor(width: Dp) = width - CHOICE_PADDING * 2

/** The first number of [columns] with which every one of [names] has room in [width], else 1. */
@Composable
internal fun mostBeside(
    names: List<String>,
    width: Dp,
    columns: List<Int>,
    style: TextStyle = MaterialTheme.typography.labelLarge,
    gap: Dp = CHOICE_GAP
): Int {
    val measurer = rememberMeasurer()
    val density = LocalDensity.current
    return remember(measurer, density, style, width, names, columns, gap) {
        columns.firstOrNull { count ->
            val each = (width - gap * (count - 1)) / count - NAME_MARGIN * 2
            val space = Constraints(maxWidth = with(density) { each.roundToPx() })
            names.all { measurer.fitsWell(it, style, TextRoom(space, NAME_LINES, density)) }
        } ?: 1
    }
}

@Composable
private fun ChoiceBlock(rows: List<List<Choice>>, modifier: Modifier = Modifier, columns: Int = 1) {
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
    ) { Choices(rows, columns) }
}

private val ICON_ROOM = 27.dp
