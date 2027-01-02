package io.github.varitras.denoncontrol.ui.more

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Background
import io.github.varitras.denoncontrol.ui.Phone
import io.github.varitras.denoncontrol.ui.theme.Sizes
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
class ColourChoicesTest {
    @get:Rule
    val screen = createComposeRule()

    private var accent by mutableStateOf(AccentSource.Blue)
    private var background by mutableStateOf(Background.BlueGrey)

    private fun show(fontScale: Float = 1f) = screen.setContent {
        Phone(fontScale, Locale.ENGLISH, isDark = false) {
            Column(Modifier.width(320.dp)) {
                AccentChoice(accent, background) { accent = it }
                BackgroundChoice(accent, background) { background = it }
            }
        }
    }

    private val accents = listOf("Blue", "Turquoise", "Green", "Olive", "Amber", "Red", "Pink", "Violet", "Phone")
    private val backgrounds = listOf("Blue-grey", "Neutral", "Tinted", "White")

    @Test
    fun `each colour is one of several to choose, large enough for a finger`() {
        show()
        val isRadioButton = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.RadioButton)
        for (name in accents + backgrounds) {
            screen.onNodeWithText(name)
                .assert(isRadioButton)
                .assertHeightIsAtLeast(Sizes.touch)
                .assertWidthIsAtLeast(Sizes.touch)
                .performClick()
                .assertIsSelected()
        }
        assertEquals(AccentSource.Wallpaper to Background.Plain, accent to background)
    }

    @Test
    fun `names without room beside each other go on in the next row`() {
        show(fontScale = 2f)
        fun bounds(name: String) = screen.onNodeWithText(name).getUnclippedBoundsInRoot()
        assertTrue(bounds("Blue").top < bounds("Olive").top)
        assertTrue(bounds("Amber").right <= 320.dp)
    }

    @Test
    @Config(qualifiers = "+night")
    fun `the plain background is called black in the dark`() {
        show()
        screen.onNodeWithText("Black").assertExists()
        screen.onNodeWithText("White").assertDoesNotExist()
    }
}
