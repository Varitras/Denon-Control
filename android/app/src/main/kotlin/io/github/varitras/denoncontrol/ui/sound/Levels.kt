package io.github.varitras.denoncontrol.ui.sound

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.LevelView
import io.github.varitras.denoncontrol.ui.parts.readAs
import io.github.varitras.denoncontrol.ui.parts.unspoken
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.theme.withTabularDigits
import io.github.varitras.denoncontrol.ui.writtenNumber
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

/** Milliseconds a value let go stays before the receiver's own one is shown again. */
private const val ANSWER_TIME = 3_000L

/** With a sign, since zero is in the middle; `–` while the receiver has not told it. */
@Composable
private fun levelText(value: Float?, step: Float): String {
    if (value == null) return stringResource(R.string.value_unknown)
    val number = writtenNumber(value, step, LocalConfiguration.current.locales[0])
    return stringResource(R.string.decibels, if (value > 0) "+$number" else number)
}

@Composable
private fun LevelName(name: String, value: String, isEnabled: Boolean, modifier: Modifier) = Row(
    modifier.fillMaxWidth().greyedUnless(isEnabled),
    Arrangement.spacedBy(Spacing.gap),
    Alignment.CenterVertically
) {
    Text(name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
    val colours = MaterialTheme.colorScheme
    Text(
        value,
        Modifier.readAs(value),
        color = colours.primary,
        style = MaterialTheme.typography.titleMedium.withTabularDigits
    )
}

/** A level on a slider; [set] is told of the value the finger lets go. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LevelRow(name: String, level: LevelView, isCurrent: Boolean, modifier: Modifier, set: (Float) -> Unit) {
    /** What the finger asks for, until the receiver tells its value. */
    var wanted by remember { mutableStateOf<Float?>(null) }
    var isDragging by remember { mutableStateOf(false) }

    /** Counted, since a tap begins and ends between two frames. */
    var releases by remember { mutableIntStateOf(0) }
    LaunchedEffect(level.value, releases) {
        if (isDragging || wanted == null) return@LaunchedEffect
        if (wanted != level.value) delay(ANSWER_TIME)
        wanted = null
    }
    val isEnabled = isCurrent && level.block == null && level.value != null
    val shown = wanted ?: level.value
    val text = levelText(shown, level.step)
    Column(modifier.padding(horizontal = Spacing.page, vertical = 10.dp)) {
        // The slider says both.
        LevelName(name, text, isEnabled, Modifier.unspoken())
        Reason(level.block)
        val slider = rememberSliderState(shown ?: 0f, 0, level.minimum..level.maximum)
        SideEffect { slider.value = shown ?: 0f }
        Slider(
            slider,
            {
                isDragging = true
                wanted = (it / level.step).roundToInt() * level.step
            },
            Modifier.semantics {
                contentDescription = name
                stateDescription = text
            },
            isEnabled,
            onValueChangeFinished = {
                isDragging = false
                releases++
                wanted?.takeIf { it != level.value }?.let(set)
            },
            track = { SliderDefaults.CenteredTrack(it, enabled = isEnabled) }
        )
    }
}

/** A level the receiver only takes steps for, and whose value it tells after one. */
@Composable
internal fun StepRow(name: String, level: LevelView, isCurrent: Boolean, modifier: Modifier, step: (Boolean) -> Unit) {
    val isEnabled = isCurrent && level.block == null
    val value = level.value
    Column(
        modifier.padding(horizontal = Spacing.page, vertical = 10.dp),
        Arrangement.spacedBy(Spacing.gap)
    ) {
        Column {
            LevelName(name, levelText(value, level.step), isEnabled, Modifier.semantics(mergeDescendants = true) {})
            Reason(level.block)
            if (isEnabled && value == null) Quiet(stringResource(R.string.level_told_after_step))
        }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.gap)) {
            val canLower = isEnabled && (value == null || value > level.minimum)
            val canRaise = isEnabled && (value == null || value < level.maximum)
            StepButton(Icons.Rounded.Remove, stringResource(R.string.level_lower, name), canLower) { step(false) }
            StepButton(Icons.Rounded.Add, stringResource(R.string.level_raise, name), canRaise) { step(true) }
        }
    }
}

@Composable
private fun RowScope.StepButton(icon: ImageVector, name: String, isEnabled: Boolean, step: () -> Unit) =
    FilledTonalButton(step, Modifier.weight(1f).heightIn(min = Sizes.touch), isEnabled, Shapes.button) {
        Icon(icon, name)
    }
