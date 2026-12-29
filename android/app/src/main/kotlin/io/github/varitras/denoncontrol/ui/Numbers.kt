package io.github.varitras.denoncontrol.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.receiver.VolumeState
import java.text.DecimalFormat
import java.text.DecimalFormatSymbols
import java.util.Locale

private const val MINUS = '\u2212'

private const val ONE_DECIMAL = "0.0"
private const val WHOLE = "0"

/** The way [locale] writes it, with a decimal place where the [step] needs one. */
fun writtenNumber(value: Float, step: Float, locale: Locale): String {
    val symbols = DecimalFormatSymbols.getInstance(locale).apply { minusSign = MINUS }
    val pattern = if (step % 1f == 0f) WHOLE else ONE_DECIMAL
    // Adding zero turns -0.0 into 0.0.
    return DecimalFormat(pattern, symbols).format(value + 0f)
}

/** The volume in the receiver's own scale, and in the other one. */
data class VolumeText(val main: String, val other: String)

/** [minimum] is the volume at which the receiver's other scale begins; all in decibels. */
@Composable
fun volumeText(decibels: Float, minimum: Float, step: Float, scale: VolumeScale): VolumeText {
    val locale = LocalConfiguration.current.locales[0]
    val written = remember(decibels, step, locale) { writtenNumber(decibels, step, locale) }
    val absolute = remember(decibels, minimum, step, locale) { writtenNumber(decibels - minimum, step, locale) }
    val relative = stringResource(R.string.decibels, written)
    return when (scale) {
        VolumeScale.ABSOLUTE -> VolumeText(main = absolute, other = relative)
        VolumeScale.DECIBELS -> VolumeText(main = relative, other = absolute)
    }
}

/** What the main zone's volume changes by. */
private const val MAIN_ZONE_STEP = 0.5f

@Composable
fun volumeText(volume: VolumeState): VolumeText? =
    volume.decibels?.let { volumeText(it, volume.minimum, MAIN_ZONE_STEP, volume.scale) }
