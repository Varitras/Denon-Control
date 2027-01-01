package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing

/** The names of pages beside one another, of which the one at [current] is shown. */
@Composable
fun Tabs(names: List<String>, current: Int, modifier: Modifier = Modifier, choose: (Int) -> Unit) {
    val colours = MaterialTheme.colorScheme
    Row(
        modifier
            .fillMaxWidth()
            .clip(Shapes.tile)
            .background(colours.surfaceContainer)
            .padding(4.dp)
            .selectableGroup(),
        Arrangement.spacedBy(4.dp)
    ) {
        names.forEachIndexed { index, name ->
            val isChosen = index == current
            val behind by animateColorAsState(if (isChosen) colours.secondaryContainer else Color.Transparent)
            Box(
                Modifier
                    .weight(1f)
                    .heightIn(min = Sizes.touch)
                    .clip(Shapes.choice)
                    .background(behind)
                    .selectable(isChosen, role = Role.Tab) { choose(index) }
                    .padding(horizontal = Spacing.gap / 2),
                Alignment.Center
            ) {
                FittingText(
                    name,
                    MaterialTheme.typography.labelLarge,
                    colour = if (isChosen) colours.onSecondaryContainer else colours.onSurfaceVariant,
                    textAlign = TextAlign.Center
                )
            }
        }
    }
}
