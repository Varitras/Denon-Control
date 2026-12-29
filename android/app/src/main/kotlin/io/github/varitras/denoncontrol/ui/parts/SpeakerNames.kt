package io.github.varitras.denoncontrol.ui.parts

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.SpeakerView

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

/** From the front to the back, then those above; each stands for its pair, too. */
private val ORDER =
    listOf("F", "C", "SW", "FW", "S", "SB", "FH", "TF", "FD", "CH", "SH", "TM", "SD", "TS", "RH", "TR", "BD")

/** The receiver lists its speakers in no order of use; one this version does not know comes last. */
fun List<SpeakerView>.inOrder(): List<SpeakerView> = sortedWith(
    compareBy(
        { speaker ->
            val place = if (speaker.label in MIDDLE) speaker.label else speaker.label.dropLast(1)
            ORDER.indexOf(place).takeIf { it >= 0 } ?: ORDER.size
        },
        SpeakerView::label
    )
)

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
