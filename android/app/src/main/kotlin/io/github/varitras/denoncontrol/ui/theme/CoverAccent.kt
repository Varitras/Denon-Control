package io.github.varitras.denoncontrol.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.core.graphics.ColorUtils

/** What text needs against what is behind it. */
const val TEXT_CONTRAST = 4.5

/** The same for what is a picture and not read. */
const val SIGN_CONTRAST = 3.0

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
    return accent.takeIf { it.isLegible(isDark) }
}

/** The accent of the phone's wallpaper; `null` if it were hard to read. */
@Composable
fun wallpaperAccent(isDark: Boolean): Accent? {
    val context = LocalContext.current
    return remember(context, isDark) {
        val colours = if (isDark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        Accent(colours.primary, colours.onPrimary, colours.secondaryContainer, colours.onSecondaryContainer)
            .takeIf { it.isLegible(isDark) }
    }
}

/** Whether the app can be read in this accent. */
fun Accent.isLegible(isDark: Boolean): Boolean = colourScheme(isDark, this).hardToRead().isEmpty()

/** A colour on another, as they stand in the app. */
data class ColourPair(val name: String, val front: Color, val behind: Color, val least: Double) {
    val contrast: Double get() = ColorUtils.calculateContrast(front.toArgb(), behind.toArgb())
}

/** The pairs of colours the app uses that have too little contrast. */
fun ColorScheme.hardToRead(): List<ColourPair> = (texts() + signs()).filter { it.contrast < it.least }

private fun ColorScheme.texts(): List<ColourPair> {
    val pages = listOf(surface, surfaceContainerLow, surfaceContainer, surfaceContainerHigh)
    val anywhere = mapOf(
        "text" to onSurface,
        "quiet text" to onSurfaceVariant,
        "accent" to primary,
        "converted value" to tertiary
    )
    return anywhere.flatMap { (name, text) -> pages.map { ColourPair("$name on a page", text, it, TEXT_CONTRAST) } } +
        listOf(
            ColourPair("text on a control", onSurface, surfaceContainerHighest, TEXT_CONTRAST),
            ColourPair("silent speaker", onSurfaceVariant, surfaceContainer, TEXT_CONTRAST),
            ColourPair("text on the accent", onPrimary, primary, TEXT_CONTRAST),
            ColourPair("text on what is chosen", onSecondaryContainer, secondaryContainer, TEXT_CONTRAST),
            ColourPair("words on a picture", Color.White, PictureShade.compositeOver(Color.White), TEXT_CONTRAST),
            ColourPair("text on the muted volume", surface, outline, TEXT_CONTRAST),
            ColourPair("converted value on its tint", tertiary, convertedBackground, TEXT_CONTRAST),
            ColourPair("quiet text on that tint", onSurfaceVariant, convertedBackground, TEXT_CONTRAST),
            ColourPair("message", inverseOnSurface, inverseSurface, TEXT_CONTRAST),
            ColourPair("button in a message", inversePrimary, inverseSurface, TEXT_CONTRAST)
        )
}

private fun ColorScheme.signs(): List<ColourPair> = listOf(
    ColourPair("sign on a control", onSurfaceVariant, surfaceContainerHighest, SIGN_CONTRAST),
    ColourPair("accent sign on a control", primary, surfaceContainerHighest, SIGN_CONTRAST),
    ColourPair("switched off", outline, surface, SIGN_CONTRAST),
    ColourPair("edge of a silent speaker", outline, surfaceContainer, SIGN_CONTRAST),
    ColourPair("chosen speaker", tertiary, surfaceContainer, SIGN_CONTRAST)
)
