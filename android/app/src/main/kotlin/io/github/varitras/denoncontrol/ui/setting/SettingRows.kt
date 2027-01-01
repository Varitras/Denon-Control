package io.github.varitras.denoncontrol.ui.setting

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.SettingChange
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.core.SettingView
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.receiver.isKnown
import io.github.varitras.denoncontrol.ui.blockText
import io.github.varitras.denoncontrol.ui.equalizerBlockText
import io.github.varitras.denoncontrol.ui.parts.Choice
import io.github.varitras.denoncontrol.ui.parts.ChoiceGrid
import io.github.varitras.denoncontrol.ui.parts.NameAndValue
import io.github.varitras.denoncontrol.ui.parts.QuestionDialog
import io.github.varitras.denoncontrol.ui.parts.Quiet
import io.github.varitras.denoncontrol.ui.parts.RowGroup
import io.github.varitras.denoncontrol.ui.parts.SharedReason
import io.github.varitras.denoncontrol.ui.parts.SliderScale
import io.github.varitras.denoncontrol.ui.parts.SwitchRow
import io.github.varitras.denoncontrol.ui.parts.ValueSlider
import io.github.varitras.denoncontrol.ui.parts.dashOrReason
import io.github.varitras.denoncontrol.ui.parts.rememberFingerValue
import io.github.varitras.denoncontrol.ui.parts.sharedBlock
import io.github.varitras.denoncontrol.ui.parts.unlessSaid
import io.github.varitras.denoncontrol.ui.theme.Sizes
import io.github.varitras.denoncontrol.ui.theme.Spacing
import kotlin.math.roundToInt

/** A finger hardly finds single milliseconds among hundreds of them; the buttons beside do. */
private const val SLIDER_MILLISECONDS = 10

private typealias SendSetting = (SettingChange, answered: (Boolean) -> Unit) -> Unit

/** What a row shows besides the setting's value. */
private class RowState(
    val name: String,
    val note: String?,
    val isEnabled: Boolean,
    /** Greyed by itself, unlike all of them while the page or this row still waits for the receiver. */
    val isGreyed: Boolean
)

/**
 * All [settings] in one group, and [others] below them; a reason the settings share stands above it.
 * [notes] stand below the name of their setting while nothing locks it.
 */
@Composable
fun SettingGroup(
    settings: List<SettingView>,
    isCurrent: Boolean,
    controls: ReceiverControls,
    modifier: Modifier = Modifier,
    others: List<@Composable (Modifier) -> Unit> = emptyList(),
    notes: Map<SettingId, String> = emptyMap()
) {
    val shared = sharedBlock(settings.map(SettingView::block))
    SharedReason(shared)
    RowGroup(
        settings.map<_, @Composable (Modifier) -> Unit> { setting ->
            { shape -> key(setting.id) { SettingRow(setting, shared, notes[setting.id], isCurrent, controls, shape) } }
        } + others,
        modifier
    )
}

@Composable
private fun SettingRow(
    setting: SettingView,
    shared: BlockReason?,
    note: String?,
    isCurrent: Boolean,
    controls: ReceiverControls,
    modifier: Modifier
) {
    val words = if (setting.id == SettingId.GRAPHIC_EQ) ::equalizerBlockText else ::blockText
    // The value of before, or of now and without word yet whether it can be changed, needs no dash.
    val isValueThere = setting.block == BlockReason.NOT_READ_YET && setting.value.isKnown
    val reason = dashOrReason(setting.block.unlessSaid(shared).takeUnless { isValueThere }, words)
    val state = RowState(
        settingName(setting.id),
        reason ?: note ?: aboutSetting(setting.id),
        isEnabled = isCurrent && setting.block == null,
        isGreyed = isCurrent && setting.block != null && setting.block != BlockReason.NOT_READ_YET
    )
    val send: SendSetting = { change, answered -> controls.setSetting(setting.id, change, answered) }
    when (val value = setting.value) {
        is SettingValue.Switch ->
            SwitchRow(
                state.name,
                state.note,
                value.on == true,
                modifier,
                { send(SettingChange.Switch(it)) {} },
                isEnabled = state.isEnabled,
                isGreyed = state.isGreyed
            )

        is SettingValue.Choice -> ChoiceRow(setting, value, state, modifier, send)

        is SettingValue.Number -> NumberRow(value, state, modifier, send)
    }
}

@Composable
private fun ChoiceRow(
    setting: SettingView,
    value: SettingValue.Choice,
    state: RowState,
    modifier: Modifier,
    send: SendSetting
) {
    val question = questionBefore(setting.id)
    // A question for a setting that is locked by now has no answer any more.
    var asked by remember(state.isEnabled) { mutableStateOf<SettingOption?>(null) }
    val choices = value.options.map { option ->
        val name = optionName(option)
        Choice(
            listOf(name),
            isChosen = option == value.chosen,
            isEnabled = state.isEnabled,
            isAvailable = !state.isGreyed,
            // Several settings have the same words to choose from.
            spoken = stringResource(R.string.setting_option, state.name, name)
        ) {
            when {
                option == value.chosen -> Unit
                question == null -> send(SettingChange.Option(option)) {}
                else -> asked = option
            }
        }
    }
    val foreign = value.chosen?.takeIf { it !in value.options }?.let { optionName(it) }
    Column(modifier.padding(vertical = Spacing.gap), Arrangement.spacedBy(Spacing.gap)) {
        Column(Modifier.padding(horizontal = Spacing.page)) {
            NameAndValue(state.name, foreign, isEnabled = !state.isGreyed)
            state.note?.let { Quiet(it) }
        }
        ChoiceGrid(choices, Modifier.padding(horizontal = Spacing.gap))
    }
    val option = asked ?: return
    if (question != null) QuestionDialog(question, close = { asked = null }) { send(SettingChange.Option(option)) {} }
}

@Composable
private fun NumberRow(value: SettingValue.Number, state: RowState, modifier: Modifier, send: SendSetting) {
    val told = value.value
    val finger = rememberFingerValue(told, state.isEnabled)
    val shown = finger.wanted ?: told
    val text = numberText(shown, value.unit)
    val sendNumber = { number: Int, answered: (Boolean) -> Unit -> send(SettingChange.Number(number), answered) }
    val isFine = value.unit == SettingUnit.MILLISECONDS
    val ask = { number: Int -> finger.ask(number, told, sendNumber) }
    Column(modifier.padding(horizontal = Spacing.page, vertical = 10.dp)) {
        NameAndValue(state.name, text, isEnabled = !state.isGreyed)
        // The dash stands at the value's place already.
        state.note?.takeIf { shown != null }?.let { Quiet(it) }
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Spacing.gap), Alignment.CenterVertically) {
            val number = shown ?: value.minimum
            if (isFine) {
                val canLower = state.isEnabled && number > value.minimum
                StepButton(Icons.Rounded.Remove, R.string.level_lower, state.name, canLower) {
                    ask(number - value.step)
                }
            }
            ValueSlider(
                state.name,
                text,
                number.toFloat(),
                SliderScale(value.minimum.toFloat()..value.maximum.toFloat(), isCentred = false),
                state.isEnabled,
                Modifier.weight(1f),
                letGo = { finger.letGo(told, sendNumber) }
            ) {
                val step = if (isFine) SLIDER_MILLISECONDS else value.step
                finger.hold(((it / step).roundToInt() * step).coerceIn(value.minimum, value.maximum))
            }
            if (isFine) {
                val canRaise = state.isEnabled && number < value.maximum
                StepButton(Icons.Rounded.Add, R.string.level_raise, state.name, canRaise) { ask(number + value.step) }
            }
        }
    }
}

@Composable
private fun StepButton(icon: ImageVector, label: Int, name: String, isEnabled: Boolean, step: () -> Unit) =
    FilledTonalIconButton(step, Modifier.size(Sizes.touch), isEnabled) { Icon(icon, stringResource(label, name)) }
