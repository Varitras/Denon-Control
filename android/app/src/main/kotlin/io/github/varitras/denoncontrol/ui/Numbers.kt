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

/** With one decimal place, the way [locale] writes it. */
fun oneDecimal(value: Float, locale: Locale): String {
    val symbols = DecimalFormatSymbols.getInstance(locale).apply { minusSign = MINUS }
    // Adding zero turns -0.0 into 0.0.
    return DecimalFormat("0.0", symbols).format(value + 0f)
}

/** The volume in the receiver's own scale, and in the other one. */
data class VolumeText(val main: String, val other: String)

@Composable
fun volumeText(volume: VolumeState): VolumeText? {
    val decibels = volume.decibels ?: return null
    val locale = LocalConfiguration.current.locales[0]
    val written = remember(decibels, locale) { oneDecimal(decibels, locale) }
    val absolute = remember(decibels, volume.minimum, locale) { oneDecimal(decibels - volume.minimum, locale) }
    val relative = stringResource(R.string.decibels, written)
    return when (volume.scale) {
        VolumeScale.ABSOLUTE -> VolumeText(main = absolute, other = relative)
        VolumeScale.DECIBELS -> VolumeText(main = relative, other = absolute)
    }
}
