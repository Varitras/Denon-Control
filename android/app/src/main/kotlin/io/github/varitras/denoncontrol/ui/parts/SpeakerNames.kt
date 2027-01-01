package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R

private val MIDDLE = mapOf(
    "C" to R.string.speaker_center,
    "SW" to R.string.speaker_subwoofer,
    "SB" to R.string.speaker_surround_back,
    "CH" to R.string.speaker_center_height,
    "TS" to R.string.speaker_top_surround
)

/** Each of them also with an `L` or `R` at the end. */
private val PAIRS = mapOf(
    "F" to R.string.speaker_front,
    "FW" to R.string.speaker_front_wide,
    "S" to R.string.speaker_surround,
    "SB" to R.string.speaker_surround_back,
    "FH" to R.string.speaker_front_height,
    "TF" to R.string.speaker_top_front,
    "FD" to R.string.speaker_front_dolby,
    "SH" to R.string.speaker_surround_height,
    "TM" to R.string.speaker_top_middle,
    "SD" to R.string.speaker_surround_dolby,
    "RH" to R.string.speaker_rear_height,
    "TR" to R.string.speaker_top_rear,
    "BD" to R.string.speaker_back_dolby
)

/** A pair of speakers, or one without a partner. */
private val GROUPS = mapOf(
    "FRO" to R.string.speaker_front,
    "CEN" to R.string.speaker_center,
    "SUA" to R.string.speaker_surround,
    "SBK" to R.string.speaker_surround_back,
    "FRH" to R.string.speaker_front_height,
    "TFR" to R.string.speaker_top_front,
    "TPM" to R.string.speaker_top_middle,
    "TPR" to R.string.speaker_top_rear,
    "RHE" to R.string.speaker_rear_height,
    "SHE" to R.string.speaker_surround_height,
    "FRD" to R.string.speaker_front_dolby,
    "SUD" to R.string.speaker_surround_dolby,
    "BKD" to R.string.speaker_back_dolby,
    "TPS" to R.string.speaker_top_surround,
    "CHE" to R.string.speaker_center_height
)

/** As [speakerName], for the letters of a pair. */
@Composable
fun speakerGroupName(group: String): String = GROUPS[group]?.let { stringResource(it) } ?: group

/** The receiver's letters in words; the letters themselves for one this version does not know. */
@Composable
fun speakerName(label: String): String {
    MIDDLE[label]?.let { return stringResource(it) }
    val pair = PAIRS[label.dropLast(1)]
    val side = when (label.last()) {
        'L' -> R.string.speaker_left
        'R' -> R.string.speaker_right
        else -> null
    }
    if (pair == null || side == null) return label
    return stringResource(side, stringResource(pair))
}
