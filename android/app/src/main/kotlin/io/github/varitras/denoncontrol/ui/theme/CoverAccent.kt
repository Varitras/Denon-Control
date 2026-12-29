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

/** What text needs against what is behind it. */
const val TEXT_CONTRAST = 4.5

private const val ACCENT_CHROMA = 36f
private const val CONTAINER_CHROMA = 16f

private fun tone(hue: Float, chroma: Float, tone: Float) = Color(ColorUtils.M3HCTToColor(hue, chroma, tone))

/** The app's accent in another [hue], as light and as strong as its own; `null` if it were hard to read. */
fun accentOf(hue: Float, isDark: Boolean): Accent? {
    val accent = if (isDark) {
        Accent(
            primary = tone(hue, ACCENT_CHROMA, 80f),
            onPrimary = tone(hue, ACCENT_CHROMA, 20f),
            secondaryContainer = tone(hue, CONTAINER_CHROMA, 30f),
            onSecondaryContainer = tone(hue, CONTAINER_CHROMA, 90f)
        )
    } else {
        Accent(
            primary = tone(hue, ACCENT_CHROMA, 40f),
            onPrimary = Color.White,
            secondaryContainer = tone(hue, CONTAINER_CHROMA, 88f),
            onSecondaryContainer = tone(hue, CONTAINER_CHROMA, 20f)
        )
    }
    return accent.takeIf { it.isLegible(colourScheme(isDark)) }
}

/** The accent of the phone's wallpaper; `null` if it were hard to read. */
@Composable
fun wallpaperAccent(isDark: Boolean): Accent? {
    val context = LocalContext.current
    return remember(context, isDark) {
        val colours = if (isDark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        Accent(colours.primary, colours.onPrimary, colours.secondaryContainer, colours.onSecondaryContainer)
            .takeIf { it.isLegible(colourScheme(isDark)) }
    }
}

/** Whether every pair of text and background with this accent has enough contrast on [colours]. */
fun Accent.isLegible(colours: ColorScheme): Boolean = listOf(
    onPrimary to primary,
    onSecondaryContainer to secondaryContainer,
    primary to colours.surface,
    primary to colours.surfaceContainer
).all { (text, behind) -> contrast(text, behind) >= TEXT_CONTRAST }

fun contrast(text: Color, behind: Color): Double = ColorUtils.calculateContrast(text.toArgb(), behind.toArgb())
