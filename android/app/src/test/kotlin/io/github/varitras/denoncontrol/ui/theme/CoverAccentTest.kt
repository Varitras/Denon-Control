package io.github.varitras.denoncontrol.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.core.graphics.ColorUtils
import io.github.varitras.denoncontrol.tiles.dominantHue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class CoverAccentTest {
    private fun colour(hue: Float, chroma: Float = 40f, tone: Float = 50f) = ColorUtils.M3HCTToColor(hue, chroma, tone)

    private fun picture(vararg parts: Pair<Int, Int>) =
        parts.flatMap { (colour, count) -> List(count) { colour } }.toIntArray()

    @Test
    fun `the most colourful part of a picture gives the hue`() {
        val hue = dominantHue(picture(colour(20f) to 300, colour(200f) to 100, 0xFF101010.toInt() to 600))
        assertEquals(20f, hue!!, 3f)
        assertEquals(355f, dominantHue(picture(colour(355f) to 300, colour(5f) to 200))!!, 4f)
    }

    @Test
    fun `a grey picture has no colour, a coloured speck does not change that`() {
        val grey = 0xFF808080.toInt()
        assertNull(dominantHue(picture(grey to 1000)))
        assertNull(dominantHue(picture(grey to 1000, colour(20f) to 30)))
    }

    @Test
    fun `every hue gives an accent that can be read`() {
        for (isDark in listOf(true, false)) {
            for (hue in 0 until 360 step 5) {
                val accent = accentOf(hue.toFloat(), isDark)
                assertNotNull("$hue $isDark", accent)
                assertTrue(contrast(accent!!.primary, colourScheme(isDark).surfaceContainer) >= TEXT_CONTRAST)
            }
        }
    }

    @Test
    fun `an accent hard to read is refused`() {
        val good = accentOf(20f, isDark = true)!!
        val colours = colourScheme(isDark = true)
        assertTrue(good.isLegible(colours))
        assertFalse(good.copy(primary = Color(0xFF5A3A40)).isLegible(colours))
        assertFalse(good.copy(onPrimary = Color(0xFFB08890)).isLegible(colours))
        assertFalse(good.copy(onSecondaryContainer = good.secondaryContainer).isLegible(colours))
    }
}
