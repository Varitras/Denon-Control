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
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.LevelView
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.parts.NameAndValue
import io.github.varitras.denoncontrol.ui.parts.Note
import io.github.varitras.denoncontrol.ui.parts.Reason
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.SectionHeading
import io.github.varitras.denoncontrol.ui.parts.SharedReason
import io.github.varitras.denoncontrol.ui.parts.SliderScale
import io.github.varitras.denoncontrol.ui.parts.SwitchRow
import io.github.varitras.denoncontrol.ui.parts.ValueSlider
import io.github.varitras.denoncontrol.ui.parts.dashOrReason
import io.github.varitras.denoncontrol.ui.parts.rememberFingerValue
import io.github.varitras.denoncontrol.ui.parts.sharedBlock
import io.github.varitras.denoncontrol.ui.parts.speakerName
import io.github.varitras.denoncontrol.ui.parts.unlessSaid
import io.github.varitras.denoncontrol.ui.parts.unspoken
import io.github.varitras.denoncontrol.ui.theme.Shapes
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import io.github.varitras.denoncontrol.ui.writtenNumber
import kotlin.math.roundToInt

/** Bass and treble, the subwoofers and every other speaker. */
@Composable
internal fun LevelsTab(content: HomeContent) {
    SectionHeading(stringResource(R.string.tone))
    Tone(content)
    if (content.view.sound.subwoofers.isNotEmpty()) {
        SectionHeading(stringResource(R.string.levels))
        Subwoofers(content)
    }
    if (content.view.sound.channels.isNotEmpty()) {
        SectionHeading(stringResource(R.string.every_speaker))
        Speakers(content)
    }
}

@Composable
private fun Tone(content: HomeContent) {
    val sound = content.view.sound
    RowGroup(
        listOf(
            { shape -> ToneControlRow(sound.toneControl, content, shape) },
            { shape -> LevelRow(stringResource(R.string.bass), sound.bass, LevelControl.Bass, content, shape) },
            { shape -> LevelRow(stringResource(R.string.treble), sound.treble, LevelControl.Treble, content, shape) }
        )
    )
}

@Composable
private fun ToneControlRow(isOn: Boolean?, content: HomeContent, modifier: Modifier) {
    // Read together with the levels it switches.
    val isToCome = content.view.sound.bass.block == BlockReason.NOT_READ_YET
    val block = if (isToCome) BlockReason.NOT_READ_YET else BlockReason.NOT_OFFERED
    SwitchRow(
        stringResource(R.string.tone_control),
        dashOrReason(block.takeIf { isOn == null && content.isCurrent }),
        isOn == true,
        modifier,
        content.controls::setToneControl,
        isEnabled = content.isCurrent && isOn != null,
        isGreyed = content.isCurrent && isOn == null
    )
}

@Composable
private fun Subwoofers(content: HomeContent) {
    val subwoofers = content.view.sound.subwoofers
    RowGroup(
        subwoofers.mapIndexed { index, level ->
            { shape ->
                val number = index + 1
                val name = if (subwoofers.size == 1) {
                    stringResource(R.string.speaker_subwoofer)
                } else {
                    stringResource(R.string.subwoofer_number, number)
                }
                LevelRow(name, level, LevelControl.Subwoofer(number.toUByte()), content, shape)
            }
        }
    )
}

/** What all of them have to say is said once, for there may be a dozen. */
@Composable
private fun Speakers(content: HomeContent) {
    val speakers = content.view.sound.channels
    val shared = sharedBlock(speakers.map { it.level.block })
    SharedReason(shared)
    val isUntold = speakers.any { it.level.block == null && it.level.value == null }
    if (isUntold && content.isCurrent) Note(stringResource(R.string.level_told_after_step))
    RowGroup(
        speakers.map { speaker ->
            { shape ->
                StepRow(speakerName(speaker.channel), speaker.level, shared, content.isCurrent, shape) {
                    content.controls.stepChannelLevel(speaker.channel, it)
                }
            }
        }
    )
}

/** With a sign, since zero is in the middle; `–` while the receiver has not told it. */
@Composable
private fun levelText(value: Float?, step: Float): String {
    if (value == null) return stringResource(R.string.value_unknown)
    val number = writtenNumber(value, step, LocalConfiguration.current.locales[0])
    return stringResource(R.string.decibels, if (value > 0) "+$number" else number)
}

/** A level on a slider; it is set to where the finger lets go. */
@Composable
private fun LevelRow(name: String, level: LevelView, control: LevelControl, content: HomeContent, modifier: Modifier) {
    val isEnabled = content.isCurrent && level.block == null && level.value != null
    val finger = rememberFingerValue(level.value, isEnabled)
    val shown = finger.wanted ?: level.value
    val text = levelText(shown, level.step)
    Column(modifier.padding(horizontal = Spacing.page, vertical = 10.dp)) {
        // The slider says both. Without a connection the page greys all of it.
        NameAndValue(name, text, isEnabled || !content.isCurrent, Modifier.unspoken())
        Reason(level.block)
        ValueSlider(
            name,
            text,
            shown ?: 0f,
            SliderScale(level.minimum..level.maximum, isCentred = true),
            isEnabled,
            letGo = {
                finger.letGo(level.value) { value, answered -> content.controls.setLevel(control, value, answered) }
            }
        ) { finger.hold((it / level.step).roundToInt() * level.step) }
    }
}

/** A level the receiver only takes steps for; [shared] is the reason said above all of them. */
@Composable
private fun StepRow(
    name: String,
    level: LevelView,
    shared: BlockReason?,
    isCurrent: Boolean,
    modifier: Modifier,
    step: (Boolean) -> Unit
) {
    val isEnabled = isCurrent && level.block == null
    val value = level.value
    Column(
        modifier.padding(horizontal = Spacing.page, vertical = 10.dp),
        Arrangement.spacedBy(Spacing.gap)
    ) {
        Column {
            NameAndValue(
                name,
                levelText(value, level.step),
                isEnabled || !isCurrent,
                Modifier.semantics(mergeDescendants = true) {}
            )
            Reason(level.block.unlessSaid(shared))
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
