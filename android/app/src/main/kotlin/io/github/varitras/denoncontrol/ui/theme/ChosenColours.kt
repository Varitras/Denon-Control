package io.github.varitras.denoncontrol.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.core.graphics.ColorUtils
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Background

/** The accents that are nothing but a hue. */
private val HUES = mapOf(
    AccentSource.Turquoise to 200f,
    AccentSource.Green to 150f,
    AccentSource.Olive to 110f,
    AccentSource.Amber to 70f,
    AccentSource.Red to 25f,
    AccentSource.Pink to 350f,
    AccentSource.Violet to 305f
)

private const val TINT_ON_DARK = 12f
private const val TINT_ON_LIGHT = 10f

/** Of the surfaces on a black page. */
private const val BLACK_CHROMA = 2f

/** What takes the usual page to black or white, in steps of lightness from 0 to [LIGHTEST]. */
private const val DOWN_TO_BLACK = -5.5f
private const val UP_TO_WHITE = 3f
private const val LIGHTEST = 100f

/** Accents that the orange of converted values does not stand out from, and the hue that does. */
private val LIKE_ORANGE = 50f..125f
private const val CONVERTED_HUE = 200f

/** What the pages are tinted in, and the [hue] for those that take one. */
data class Ground(val background: Background = Background.BlueGrey, val hue: Float = BLUE_HUE)

private class Hct(val hue: Float, val chroma: Float, val tone: Float)

private val Color.hct: Hct get() = FloatArray(3).let {
    ColorUtils.colorToM3HCT(toArgb(), it)
    Hct(it[0], it[1], it[2])
}

/** The same scheme with its surfaces tinted for [ground], each as light beside the others as before. */
internal fun ColorScheme.on(ground: Ground, isDark: Boolean): ColorScheme {
    val (chroma, lighter) = when (ground.background) {
        Background.BlueGrey -> return this
        Background.Neutral -> 0f to 0f
        Background.Tinted -> (if (isDark) TINT_ON_DARK else TINT_ON_LIGHT) to 0f
        Background.Plain -> if (isDark) BLACK_CHROMA to DOWN_TO_BLACK else 0f to UP_TO_WHITE
    }

    fun on(surface: Color) = tone(ground.hue, chroma, (surface.hct.tone + lighter).coerceIn(0f, LIGHTEST))
    return copy(
        background = on(background),
        surface = on(surface),
        surfaceVariant = on(surfaceVariant),
        surfaceBright = on(surfaceBright),
        surfaceDim = on(surfaceDim),
        surfaceContainerLowest = on(surfaceContainerLowest),
        surfaceContainerLow = on(surfaceContainerLow),
        surfaceContainer = on(surfaceContainer),
        surfaceContainerHigh = on(surfaceContainerHigh),
        surfaceContainerHighest = on(surfaceContainerHighest)
    )
}

/** The same scheme with converted values set apart from an accent in [hue], where orange would be much like it. */
internal fun ColorScheme.withConvertedApartFrom(hue: Float, isDark: Boolean): ColorScheme {
    if (hue !in LIKE_ORANGE) return this
    val accent = accentIn(CONVERTED_HUE, isDark)
    return copy(
        tertiary = accent.primary,
        onTertiary = accent.onPrimary,
        tertiaryContainer = accent.secondaryContainer,
        onTertiaryContainer = accent.onSecondaryContainer
    )
}

/** This accent, or blue where it were hard to read on [background] in its own hue. */
internal fun Accent.orBlue(background: Background, isDark: Boolean): Accent =
    takeIf { it.isLegible(isDark, Ground(background, hue)) } ?: blue(isDark)

/** The accent the user chose. */
@Composable
fun chosenAccent(source: AccentSource, background: Background, isDark: Boolean): Accent {
    val hue = HUES[source]
    val accent = when {
        hue != null -> remember(hue, isDark) { accentIn(hue, isDark) }
        source == AccentSource.Wallpaper -> wallpaperAccent(isDark)
        else -> blue(isDark)
    }
    return remember(accent, background, isDark) { accent.orBlue(background, isDark) }
}

@Composable
private fun wallpaperAccent(isDark: Boolean): Accent {
    val context = LocalContext.current
    return remember(context, isDark) {
        val colours = if (isDark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        Accent(
            colours.primary.hct.hue,
            colours.primary,
            colours.onPrimary,
            colours.secondaryContainer,
            colours.onSecondaryContainer
        )
    }
}

/** The app in the accent [chosen]. A cover lends its hue to what is coloured, never to what is behind it. */
fun coloursOf(chosen: Accent, background: Background, coverHue: Float?, isDark: Boolean): ColorScheme {
    val ground = Ground(background, chosen.hue)
    val ofCover = coverHue?.let { accentOf(it, isDark, ground) }
    return colourScheme(isDark, ofCover ?: chosen, ground)
}
