package io.github.varitras.denoncontrol.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.core.graphics.ColorUtils
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Background
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val LEAST_APART = 60f

@RunWith(RobolectricTestRunner::class)
class ChosenColoursTest {
    @get:Rule
    val screen = createComposeRule()

    private val brightnesses = listOf(true, false)

    private fun hct(colour: Color) = FloatArray(3).also { ColorUtils.colorToM3HCT(colour.toArgb(), it) }

    private fun hue(colour: Color) = hct(colour)[0]

    private fun tone(colour: Color) = hct(colour)[2]

    private fun apart(one: Float, other: Float) = abs(one - other).let { minOf(it, 360f - it) }

    private fun surfaces(colours: ColorScheme) = listOf(
        colours.background,
        colours.surface,
        colours.surfaceVariant,
        colours.surfaceBright,
        colours.surfaceDim,
        colours.surfaceContainerLowest,
        colours.surfaceContainerLow,
        colours.surfaceContainer,
        colours.surfaceContainerHigh,
        colours.surfaceContainerHighest
    )

    private fun <T> read(of: @Composable () -> T): T {
        var read: T? = null
        screen.setContent { read = of() }
        return screen.runOnIdle { read!! }
    }

    private fun chosenAccents(isDark: Boolean) = read {
        AccentSource.entries.associateWith { source ->
            Background.entries.associateWith { chosenAccent(source, it, isDark) }
        }
    }

    private fun assertAllLegibleChosen(isDark: Boolean) {
        val problems = chosenAccents(isDark).flatMap { (source, accents) ->
            accents.flatMap { (background, accent) ->
                val colours = coloursOf(accent, background, coverHue = null, isDark)
                colours.hardToRead().map { "$source on $background, dark $isDark: ${it.name} ${it.contrast}" }
            }
        }
        assertEquals(emptyList<String>(), problems)
    }

    @Test
    fun `every accent can be read on every dark background`() = assertAllLegibleChosen(isDark = true)

    @Test
    fun `every accent can be read on every light background`() = assertAllLegibleChosen(isDark = false)

    private fun assertInHues(isDark: Boolean) {
        val hues = mapOf(
            AccentSource.Blue to 255f,
            AccentSource.Turquoise to 200f,
            AccentSource.Green to 150f,
            AccentSource.Olive to 110f,
            AccentSource.Amber to 70f,
            AccentSource.Red to 25f,
            AccentSource.Pink to 350f,
            AccentSource.Violet to 305f
        )
        val chosen = chosenAccents(isDark)
        for ((source, hue) in hues) {
            for ((background, accent) in chosen.getValue(source)) {
                assertEquals("$source on $background", hue, accent.hue)
                assertTrue("$source on $background", apart(hue, hue(accent.primary)) < 8f)
            }
        }
    }

    @Test
    fun `no dark accent falls back to blue`() = assertInHues(isDark = true)

    @Test
    fun `no light accent falls back to blue`() = assertInHues(isDark = false)

    @Test
    fun `every colour of a cover can be read on every background and is taken`() {
        val tints = listOf(25f, 110f, 200f, BLUE_HUE, 305f)
        val problems = brightnesses.flatMap { isDark ->
            tints.flatMap { tint ->
                Background.entries.flatMap { background ->
                    val chosen = accentIn(tint, isDark)
                    (0 until 360).filter { hue ->
                        val colours = coloursOf(chosen, background, hue.toFloat(), isDark)
                        val isTaken = colours.primary == accentIn(hue.toFloat(), isDark).primary
                        !isTaken || colours.hardToRead().isNotEmpty()
                    }.map { "$it on $background in $tint, dark $isDark" }
                }
            }
        }
        assertEquals(emptyList<String>(), problems.take(20))
    }

    @Test
    fun `a cover does not tint the background`() {
        for (isDark in brightnesses) {
            val chosen = accentIn(25f, isDark)
            val without = coloursOf(chosen, Background.Tinted, coverHue = null, isDark)
            val with = coloursOf(chosen, Background.Tinted, coverHue = 150f, isDark)
            assertEquals(surfaces(without), surfaces(with))
            assertNotEquals(without.primary, with.primary)
        }
    }

    @Test
    fun `an accent hard to read gives way to blue, in the tint as well`() {
        for (isDark in brightnesses) {
            val faint = accentIn(25f, isDark).run { copy(onPrimary = primary) }
            for (background in Background.entries) {
                assertEquals(blue(isDark), faint.orBlue(background, isDark))
            }
            val good = accentIn(25f, isDark)
            assertEquals(good, good.orBlue(Background.Tinted, isDark))
        }
    }

    @Test
    fun `an accent is judged on the background it stands on`() {
        val usual = accentIn(25f, isDark = true).copy(onPrimary = Color.Black)
        val onlyOnBlack = (80 downTo 30).map { usual.copy(primary = tone(25f, ACCENT_CHROMA, it.toFloat())) }
            .first { !it.isLegible(isDark = true) }
        assertEquals(onlyOnBlack, onlyOnBlack.orBlue(Background.Plain, isDark = true))
        assertEquals(blue(isDark = true), onlyOnBlack.orBlue(Background.BlueGrey, isDark = true))
    }

    @Test
    fun `blue on blue-grey is what it always was`() {
        for (isDark in brightnesses) {
            val colours = coloursOf(blue(isDark), Background.BlueGrey, coverHue = null, isDark)
            val (primary, surface) = if (isDark) 0xFF9CC3F2 to 0xFF0F1317 else 0xFF255C96 to 0xFFF6F8FB
            assertEquals(listOf(Color(primary), Color(surface)), listOf(colours.primary, colours.surface))
            assertEquals(Color(if (isDark) 0xFFF2B866 else 0xFF8A5300), colours.tertiary)
        }
    }

    private fun tinted(background: Background, isDark: Boolean) =
        surfaces(colourScheme(isDark)).zip(surfaces(colourScheme(isDark, ground = Ground(background, 25f))))

    @Test
    fun `a neutral background is grey and as light as before`() {
        for ((before, now) in brightnesses.flatMap { tinted(Background.Neutral, it) }) {
            assertTrue("$now", now.red == now.green && now.green == now.blue)
            assertEquals(tone(before), tone(now), 0.5f)
        }
    }

    @Test
    fun `a tinted background has the hue of the accent and is as light as before`() {
        for ((before, now) in tinted(Background.Tinted, isDark = true)) {
            assertEquals(tone(before), tone(now), 0.5f)
            assertTrue("$now", apart(25f, hue(now)) < 15f)
            assertEquals(12f, hct(now)[1], 2f)
        }
        val light = colourScheme(isDark = false, ground = Ground(Background.Tinted, 25f)).surfaceContainerHighest
        assertEquals(10f, hct(light)[1], 2f)
        assertTrue(apart(25f, hue(light)) < 15f)
    }

    @Test
    fun `the plain background is black in the dark and white in the light`() {
        fun plain(isDark: Boolean) = colourScheme(isDark, ground = Ground(Background.Plain, 25f))
        assertEquals(Color.Black, plain(isDark = true).surface)
        assertEquals(Color.White, plain(isDark = false).surface)
        for ((before, now) in tinted(Background.Plain, isDark = true)) {
            assertEquals((tone(before) - 5.5f).coerceAtLeast(0f), tone(now), 0.5f)
        }
        for ((before, now) in tinted(Background.Plain, isDark = false)) {
            assertEquals((tone(before) + 3f).coerceAtMost(100f), tone(now), 0.5f)
        }
    }

    @Test
    fun `a converted value stands apart from an accent much like orange`() {
        for (isDark in brightnesses) {
            for (hue in 50..125) {
                val colours = colourScheme(isDark, accentIn(hue.toFloat(), isDark))
                val distance = apart(hue(colours.primary), hue(colours.tertiary))
                assertTrue("accent $hue, dark $isDark: $distance", distance >= LEAST_APART)
            }
            for (hue in listOf(49f, 126f)) {
                assertEquals(colourScheme(isDark).tertiary, colourScheme(isDark, accentIn(hue, isDark)).tertiary)
            }
        }
    }
}
