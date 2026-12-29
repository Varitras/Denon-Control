package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.TileKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** Two heights between the lowest and the highest rows of the cinema page. */
private val TALL = 600.dp
private val USUAL = 560.dp

@RunWith(RobolectricTestRunner::class)
class TileGridViewTest {
    @get:Rule
    val screen = createComposeRule()

    private var room by mutableStateOf(TALL)

    private fun show() = screen.setContent {
        Box(Modifier.requiredHeight(room)) {
            val actions = ArrangeActions({}, {}, {}, { _, _ -> })
            TileGridView(HomePage(PageId.Cinema), isArranging = false, actions) { tile, modifier ->
                Box(modifier.testTag("${tile.kind}"))
            }
        }
    }

    private fun tileHeight(): Dp {
        screen.waitForIdle()
        return screen.onNodeWithTag("${TileKind.Sound}").getUnclippedBoundsInRoot().height
    }

    @Test
    fun `a height the page had only for a moment does not make the tiles larger`() {
        room = USUAL
        show()
        val usual = tileHeight()
        room = TALL
        assertTrue(tileHeight() > usual)
        room = USUAL
        assertEquals(usual, tileHeight())
    }

    @Test
    fun `a line that comes later takes nothing from the tiles`() {
        show()
        val before = tileHeight()
        screen.mainClock.advanceTimeBy(1_000)
        room = USUAL
        assertEquals(before, tileHeight())
        assertTrue(before > 160.dp)
    }
}
