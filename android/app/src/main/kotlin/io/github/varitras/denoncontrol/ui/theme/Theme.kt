package io.github.varitras.denoncontrol.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.io.File

/** The colours that may come from somewhere else than this file, for example from a cover. */
data class Accent(
    /** From 0 to 360, as in Material's HCT. */
    val hue: Float,
    val primary: Color,
    val onPrimary: Color,
    /** Behind what is chosen. */
    val secondaryContainer: Color,
    val onSecondaryContainer: Color
)

/** The hue of the app's blue, for what is tinted to match it. */
const val BLUE_HUE = 255f

private val BlueOnDark = Accent(
    hue = BLUE_HUE,
    primary = Color(0xFF9CC3F2),
    onPrimary = Color(0xFF0B2A4A),
    secondaryContainer = Color(0xFF34475B),
    onSecondaryContainer = Color(0xFFDCEAFB)
)

private val BlueOnLight = Accent(
    hue = BLUE_HUE,
    primary = Color(0xFF255C96),
    onPrimary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFC5D9F0),
    onSecondaryContainer = Color(0xFF12304F)
)

// The third colour marks what the receiver changed on the way through.
private fun darkColours(accent: Accent) = darkColorScheme(
    primary = accent.primary,
    onPrimary = accent.onPrimary,
    primaryContainer = Color(0xFF2C353E),
    onPrimaryContainer = Color(0xFFE6EBF1),
    inversePrimary = BlueOnLight.primary,
    secondary = Color(0xFFA9B4C0),
    onSecondary = Color(0xFF161B21),
    secondaryContainer = accent.secondaryContainer,
    onSecondaryContainer = accent.onSecondaryContainer,
    tertiary = Color(0xFFF2B866),
    onTertiary = Color(0xFF3F2600),
    tertiaryContainer = Color(0xFF5B3A08),
    onTertiaryContainer = Color(0xFFFFDDB0),
    background = Color(0xFF0F1317),
    onBackground = Color(0xFFE6EBF1),
    surface = Color(0xFF0F1317),
    onSurface = Color(0xFFE6EBF1),
    surfaceVariant = Color(0xFF2C353E),
    onSurfaceVariant = Color(0xFFA9B4C0),
    surfaceTint = accent.primary,
    inverseSurface = Color(0xFFE6EBF1),
    inverseOnSurface = Color(0xFF161B21),
    error = Color(0xFFF2B8B5),
    onError = Color(0xFF601410),
    errorContainer = Color(0xFF8C1D18),
    onErrorContainer = Color(0xFFF9DEDC),
    outline = Color(0xFF8793A0),
    outlineVariant = Color(0xFF35404A),
    surfaceBright = Color(0xFF2C353E),
    surfaceDim = Color(0xFF0F1317),
    surfaceContainerLowest = Color(0xFF0B0E11),
    surfaceContainerLow = Color(0xFF151A1F),
    surfaceContainer = Color(0xFF1A2026),
    surfaceContainerHigh = Color(0xFF1F262D),
    surfaceContainerHighest = Color(0xFF2C353E)
)

private fun lightColours(accent: Accent) = lightColorScheme(
    primary = accent.primary,
    onPrimary = accent.onPrimary,
    primaryContainer = Color(0xFFD6DEE8),
    onPrimaryContainer = Color(0xFF161B21),
    inversePrimary = BlueOnDark.primary,
    secondary = Color(0xFF4D5864),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = accent.secondaryContainer,
    onSecondaryContainer = accent.onSecondaryContainer,
    tertiary = Color(0xFF8A5300),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFFFDDB0),
    onTertiaryContainer = Color(0xFF2C1700),
    background = Color(0xFFF6F8FB),
    onBackground = Color(0xFF161B21),
    surface = Color(0xFFF6F8FB),
    onSurface = Color(0xFF161B21),
    surfaceVariant = Color(0xFFD6DEE8),
    onSurfaceVariant = Color(0xFF4D5864),
    surfaceTint = accent.primary,
    inverseSurface = Color(0xFF2B3138),
    inverseOnSurface = Color(0xFFEEF1F5),
    error = Color(0xFFB3261E),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFF9DEDC),
    onErrorContainer = Color(0xFF410E0B),
    outline = Color(0xFF65707D),
    outlineVariant = Color(0xFFC6CFD9),
    surfaceBright = Color(0xFFF6F8FB),
    surfaceDim = Color(0xFFD6DEE8),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFECF0F5),
    surfaceContainer = Color(0xFFE9EDF3),
    surfaceContainerHigh = Color(0xFFE4E9F0),
    surfaceContainerHighest = Color(0xFFD6DEE8)
)

/** Behind white words on a picture, which may itself be white. */
val PictureShade = Color.Black.copy(alpha = 0.6f)

object Spacing {
    /** Between the edge of the screen and everything on it. */
    val page = 16.dp

    /** Between two tiles, and between the parts of one control. */
    val gap = 8.dp

    /** Inside a tile. */
    val tile = 16.dp

    /** Between two rows that belong together. */
    val row = 3.dp

    /** Between two parts of a page that do not belong together. */
    val section = 24.dp

    /** In the middle of a tablet or a turned phone the page grows no wider. */
    val pageWidth = 600.dp
}

object Shapes {
    val tile = RoundedCornerShape(18.dp)

    private val groupEdge = 20.dp
    private val groupInside = 4.dp

    /** One of [count] rows that belong together: round on the outside, nearly square between them. */
    fun inGroup(index: Int, count: Int): RoundedCornerShape {
        val top = if (index == 0) groupEdge else groupInside
        val bottom = if (index == count - 1) groupEdge else groupInside
        return RoundedCornerShape(top, top, bottom, bottom)
    }

    /** The chosen part inside a tile. */
    val choice = RoundedCornerShape(13.dp)
    val button = RoundedCornerShape(12.dp)

    /** The one button that matters most. */
    val mainButton = RoundedCornerShape(28.dp)

    /** A value with its name. */
    val value = RoundedCornerShape(10.dp)

    /** What slides over the page from below. */
    val panel = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)

    /** What stands at the end of the page. */
    val sidePanel = RoundedCornerShape(topStart = 24.dp, bottomStart = 24.dp)
}

object Sizes {
    /** The volume bar and other large controls. */
    val control = 64.dp

    /** A line of a list to choose from. */
    val option = 56.dp

    /** One of several choices with a picture above its name. */
    val pictureChoice = 72.dp

    /** The smallest thing to tap. */
    val touch = 48.dp
}

private const val HEADLINE_WEIGHT = 600
private const val TITLE_WEIGHT = 560

/** Digits of the same width, so that a changing number does not move what is beside it. */
val TextStyle.withTabularDigits: TextStyle get() = copy(fontFeatureSettings = "tnum")

/** The type inside the tiles. */
object TileType {
    val name: TextStyle @Composable get() = MaterialTheme.typography.bodyMedium
    val value: TextStyle @Composable get() = MaterialTheme.typography.titleLarge.withTabularDigits

    /** For a tile one column wide. */
    val narrowName: TextStyle @Composable get() = name.copy(fontSize = 12.sp, lineHeight = 16.sp)
    val narrowValue: TextStyle @Composable get() = value.copy(fontSize = 17.sp, lineHeight = 22.sp)

    /** For several values below one another. */
    val row: TextStyle @Composable get() =
        MaterialTheme.typography.titleMedium.withTabularDigits.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val table: TextStyle @Composable get() = row.copy(fontSize = 15.sp)

    /** For the few values of a large tile. */
    val large: TextStyle @Composable get() =
        MaterialTheme.typography.displaySmall.withTabularDigits.copy(fontSize = 34.sp, lineHeight = 40.sp)
}

/** Android's own variable font; a phone without it shows its usual one. */
@OptIn(ExperimentalTextApi::class)
private fun flexibleFont(weight: Int): FontFamily {
    val file = File("/system/fonts/RobotoFlex-Regular.ttf")
    if (!file.canRead()) return FontFamily.SansSerif
    val variation = FontVariation.Settings(FontVariation.weight(weight))
    return FontFamily(Font(file, FontWeight(weight), FontStyle.Normal, variation))
}

private fun typography(): Typography {
    val headline = flexibleFont(HEADLINE_WEIGHT)
    val title = flexibleFont(TITLE_WEIGHT)
    fun TextStyle.asHeadline() =
        copy(fontFamily = headline, fontWeight = FontWeight(HEADLINE_WEIGHT), letterSpacing = (-0.01).em)

    fun TextStyle.asTitle() = copy(fontFamily = title, fontWeight = FontWeight(TITLE_WEIGHT))

    // Long German words in large type.
    fun TextStyle.hyphenated() = copy(hyphens = Hyphens.Auto)
    val base = Typography()
    return base.copy(
        displayLarge = base.displayLarge.asHeadline(),
        displayMedium = base.displayMedium.asHeadline(),
        displaySmall = base.displaySmall.asHeadline(),
        headlineLarge = base.headlineLarge.asHeadline(),
        headlineMedium = base.headlineMedium.asHeadline(),
        headlineSmall = base.headlineSmall.asHeadline().hyphenated(),
        titleLarge = base.titleLarge.asTitle().hyphenated(),
        titleMedium = base.titleMedium.asTitle().hyphenated(),
        titleSmall = base.titleSmall.asTitle(),
        bodyLarge = base.bodyLarge.hyphenated(),
        bodyMedium = base.bodyMedium.hyphenated(),
        labelLarge = base.labelLarge.asTitle()
    )
}

private val AppTypography by lazy(::typography)

/** The app's own accent. */
fun blue(isDark: Boolean): Accent = if (isDark) BlueOnDark else BlueOnLight

fun colourScheme(isDark: Boolean, accent: Accent = blue(isDark), ground: Ground = Ground()): ColorScheme =
    (if (isDark) darkColours(accent) else lightColours(accent))
        .withConvertedApartFrom(accent.hue, isDark)
        .on(ground, isDark)

/** [background] in place of the one of [colours]. */
@Composable
fun DenonControlTheme(
    isDark: Boolean = isSystemInDarkTheme(),
    colours: ColorScheme = colourScheme(isDark),
    background: Color? = null,
    content: @Composable () -> Unit
) {
    MaterialTheme(colorScheme = colours, typography = AppTypography) {
        Surface(color = background ?: colours.surface, contentColor = colours.onSurface, content = content)
    }
}
