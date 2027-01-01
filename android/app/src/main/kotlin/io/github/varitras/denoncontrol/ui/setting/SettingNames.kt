package io.github.varitras.denoncontrol.ui.setting

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.ui.parts.Question

@Composable
fun settingName(id: SettingId): String = stringResource(
    when (id) {
        SettingId.DIALOGUE_ENHANCER -> R.string.dialogue_enhancer
        SettingId.DYNAMIC_COMPRESSION -> R.string.compression
        SettingId.CINEMA_EQ -> R.string.cinema_eq
        SettingId.LOUDNESS_MANAGEMENT -> R.string.loudness_management
        SettingId.AUDIO_DELAY -> R.string.audio_delay
        SettingId.BASS_SYNC -> R.string.bass_sync
        SettingId.HEADPHONE_EQ -> R.string.headphone_eq
        SettingId.SPEAKER_VIRTUALIZER -> R.string.speaker_virtualizer
        SettingId.IMAX -> R.string.imax
        SettingId.IMAX_AUDIO -> R.string.imax_audio
        SettingId.IMAX_HIGH_PASS -> R.string.imax_high_pass
        SettingId.IMAX_LOW_PASS -> R.string.imax_low_pass
        SettingId.IMAX_SUBWOOFER_OUTPUT -> R.string.imax_subwoofer_output
        SettingId.EFFECT_LEVEL -> R.string.effect_level
        SettingId.DELAY_TIME -> R.string.delay_time
        SettingId.RESTORER -> R.string.restorer
        SettingId.CENTER_SPREAD -> R.string.center_spread
        SettingId.GRAPHIC_EQ -> R.string.graphic_eq
        SettingId.MULT_EQ -> R.string.mult_eq
        SettingId.DYNAMIC_EQ -> R.string.dynamic_eq
        SettingId.REFERENCE_LEVEL -> R.string.reference_level
        SettingId.DYNAMIC_VOLUME -> R.string.dynamic_volume
        SettingId.SPEAKER_PRESET -> R.string.speaker_preset
        SettingId.DIMMER -> R.string.display_brightness
        SettingId.HDMI_MONITOR -> R.string.hdmi_output
        SettingId.BLUETOOTH_TRANSMITTER -> R.string.headphones_bluetooth
        SettingId.BLUETOOTH_OUTPUT -> R.string.sound_through
    }
)

/** What a setting does, where its name does not say it. */
@Composable
internal fun aboutSetting(id: SettingId): String? = when (id) {
    SettingId.CINEMA_EQ -> stringResource(R.string.cinema_eq_about)
    SettingId.BLUETOOTH_TRANSMITTER -> stringResource(R.string.headphones_bluetooth_about)
    else -> null
}

/** `null` for a setting that can be changed without asking. */
@Composable
internal fun questionBefore(id: SettingId): Question? = when (id) {
    SettingId.SPEAKER_PRESET -> Question(
        stringResource(R.string.speaker_preset_question),
        stringResource(R.string.speaker_preset_about),
        stringResource(R.string.speaker_preset_load)
    )

    SettingId.HDMI_MONITOR -> Question(
        stringResource(R.string.hdmi_output_question),
        stringResource(R.string.hdmi_output_about),
        stringResource(R.string.hdmi_output_switch)
    )

    else -> null
}

@Composable
internal fun optionName(option: SettingOption): String = when (option) {
    SettingOption.Off -> stringResource(R.string.off)
    SettingOption.Automatic -> stringResource(R.string.option_automatic)
    SettingOption.Low -> stringResource(R.string.option_low)
    SettingOption.Medium -> stringResource(R.string.option_medium)
    SettingOption.High -> stringResource(R.string.option_high)
    SettingOption.Light -> stringResource(R.string.option_light)
    SettingOption.Heavy -> stringResource(R.string.option_heavy)
    SettingOption.Manual -> stringResource(R.string.audyssey_manual)
    SettingOption.LfeAndMain -> stringResource(R.string.option_lfe_and_main)
    SettingOption.Lfe -> stringResource(R.string.option_lfe)
    SettingOption.Audyssey -> stringResource(R.string.audyssey)
    SettingOption.BypassLeftRight -> stringResource(R.string.audyssey_bypass)
    SettingOption.Flat -> stringResource(R.string.audyssey_flat)
    SettingOption.Bright -> stringResource(R.string.display_bright)
    SettingOption.Dim -> stringResource(R.string.display_dim)
    SettingOption.Dark -> stringResource(R.string.display_dark)
    SettingOption.First -> stringResource(R.string.option_first)
    SettingOption.Second -> stringResource(R.string.option_second)
    SettingOption.WithSpeakers -> stringResource(R.string.sound_through_both)
    SettingOption.BluetoothOnly -> stringResource(R.string.sound_through_headphones)
    is SettingOption.Hertz -> stringResource(R.string.hertz, option.value.toInt())
    is SettingOption.Decibels -> stringResource(R.string.decibels, option.value.toString())
}

@Composable
internal fun numberText(value: Int?, unit: SettingUnit): String = when {
    value == null -> stringResource(R.string.value_unknown)
    unit == SettingUnit.MILLISECONDS -> stringResource(R.string.milliseconds, value)
    unit == SettingUnit.DECIBELS -> stringResource(R.string.decibels, value.toString())
    else -> value.toString()
}
