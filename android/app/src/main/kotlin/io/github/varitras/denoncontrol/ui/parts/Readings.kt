package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.DiracChoice
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SignalView
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.VideoValue
import java.text.DecimalFormatSymbols

private const val BIT_UNIT = " bit"
private const val FREQUENCY_UNIT = " kHz"

/** The MultEQ settings in the receiver's own words. */
private const val AUDYSSEY_OFF = "OFF"
private const val AUDYSSEY_BYPASS = "BYP.LR"
private const val AUDYSSEY_FLAT = "FLAT"
private const val AUDYSSEY_MANUAL = "MANUAL"

/** The receiver's own words, with numbers as the phone's language writes them. */
@Composable
fun readingText(reading: Reading): String = when (reading) {
    Reading.Unknown -> stringResource(R.string.value_unknown)
    Reading.NoSignal -> stringResource(R.string.value_no_signal)
    is Reading.Value -> valueText(reading.text)
}

@Composable
private fun valueText(text: String): String {
    val locale = LocalConfiguration.current.locales[0]
    return when {
        text.endsWith(BIT_UNIT) -> stringResource(R.string.bits, text.removeSuffix(BIT_UNIT))
        text.endsWith(FREQUENCY_UNIT) -> text.replace('.', DecimalFormatSymbols.getInstance(locale).decimalSeparator)
        else -> text
    }
}

private const val FAMILY_MARK = " - "
private const val DOLBY_AUDIO = "Dolby Audio$FAMILY_MARK"

/**
 * The sound format in full and in short: `Dolby Atmos - TrueHD` is above all Atmos, while in
 * `Dolby Audio - DD+` the family says nothing.
 */
@Composable
fun formatNames(format: Reading): List<String> {
    val full = readingText(format)
    val short = if (full.startsWith(DOLBY_AUDIO)) full.removePrefix(DOLBY_AUDIO) else full.substringBefore(FAMILY_MARK)
    return listOf(full, short).distinct()
}

/** One value to show: [texts] from the longest to the shortest wording. */
class Shown(
    val texts: List<String>,
    /** The receiver sends something else than what arrives. */
    val isConverted: Boolean = false,
    val spoken: String = texts.first()
) {
    constructor(text: String) : this(listOf(text))
}

/** Both sides where the receiver changes the value, else the one there is. */
@Composable
fun shown(input: Reading, output: Reading): Shown {
    val hasBoth = input is Reading.Value && output is Reading.Value
    if (hasBoth && input != output) {
        val arriving = readingText(input)
        val leaving = readingText(output)
        return Shown(
            listOf(
                stringResource(R.string.value_converted, arriving, leaving),
                stringResource(R.string.converted_to, leaving)
            ),
            isConverted = true,
            spoken = stringResource(R.string.value_converted_spoken, arriving, leaving)
        )
    }
    return Shown(readingText(if (output is Reading.Value) output else input))
}

@Composable
fun shown(value: VideoValue): Shown = shown(value.input, value.output)

/** The arriving picture; without one the receiver may still send its own menu. */
@Composable
fun shownPicture(signal: SignalView): Shown = when (signal.kind) {
    SignalKind.NOTHING -> Shown(stringResource(R.string.value_no_signal))
    SignalKind.SOUND_ONLY -> Shown(stringResource(R.string.no_picture))
    SignalKind.PICTURE, SignalKind.UNKNOWN -> shown(signal.resolution)
}

/** Known to come without one; what is still unread may turn out to have one. */
val SignalView.isWithoutPicture: Boolean
    get() = kind == SignalKind.NOTHING || kind == SignalKind.SOUND_ONLY

/** An analogue source has no sample rate, which does not mean that no signal arrives. */
val SignalView.toldSampleRate: Reading
    get() = if (sampleRate == Reading.NoSignal && format is Reading.Value) Reading.Unknown else sampleRate

/** The name set at the receiver, which has none for its streaming module. */
@Composable
fun sourceName(source: SourceView): String {
    val isNameless = source.name == source.token
    return when {
        source.followsMainZone -> stringResource(R.string.source_follow_main)
        isNameless && source.kind == SourceKind.STREAMING -> stringResource(R.string.source_streaming)
        else -> source.name
    }
}

@Composable
fun categoryName(category: SoundCategory): String = stringResource(
    when (category) {
        SoundCategory.MOVIE -> R.string.category_movie
        SoundCategory.MUSIC -> R.string.category_music
        SoundCategory.GAME -> R.string.category_game
        SoundCategory.PURE -> R.string.category_pure
    }
)

/** From the longest wording to the shortest. */
@Composable
fun diracNames(choice: DiracChoice): List<String> {
    val number = choice.slot.toInt()
    val plain = stringResource(R.string.dirac_slot, number)
    val name = choice.name ?: return listOf(plain)
    return listOf(stringResource(R.string.dirac_slot_named, number, name), name)
}

/** From the longest wording to the shortest. */
@Composable
fun roomCorrectionNames(room: RoomCorrection): List<String> = when (room) {
    RoomCorrection.None, RoomCorrection.Unknown -> listOf(stringResource(R.string.value_unknown))
    is RoomCorrection.Dirac -> diracActiveNames(room)
    is RoomCorrection.Audyssey -> audysseyNames(room)
}

@Composable
private fun diracActiveNames(dirac: RoomCorrection.Dirac): List<String> = when (val active = dirac.active) {
    DiracActive.Unknown -> listOf(stringResource(R.string.value_unknown))

    DiracActive.Off -> listOf(stringResource(R.string.off))

    is DiracActive.Slot ->
        dirac.slots.find { it.slot == active.slot }?.let { diracNames(it) }
            ?: listOf(stringResource(R.string.dirac_slot, active.slot.toInt()))
}

@Composable
private fun audysseyNames(audyssey: RoomCorrection.Audyssey): List<String> {
    // In short: without a calibration nothing is corrected.
    if (audyssey.calibrated ==
        false
    ) {
        return listOf(stringResource(R.string.not_calibrated), stringResource(R.string.off))
    }
    val name = when (audyssey.mode) {
        null -> stringResource(R.string.value_unknown)
        AUDYSSEY_OFF -> stringResource(R.string.off)
        AUDYSSEY_BYPASS -> stringResource(R.string.audyssey_bypass)
        AUDYSSEY_FLAT -> stringResource(R.string.audyssey_flat)
        AUDYSSEY_MANUAL -> stringResource(R.string.audyssey_manual)
        else -> stringResource(R.string.audyssey)
    }
    return listOf(name)
}
