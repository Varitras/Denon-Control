package io.github.varitras.denoncontrol.ui.remote

import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.receiver.ReceiverControls
import io.github.varitras.denoncontrol.ui.notingControls
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The keys as they stand on a large tile and in the sheet. */
@RunWith(RobolectricTestRunner::class)
class RemoteKeysTest {
    @get:Rule
    val screen = createComposeRule()

    private val asked = mutableListOf<String>()
    private val controls = object : ReceiverControls by notingControls({ error("not expected: $it") }) {
        override fun pressRemoteKey(key: RemoteKey, isHeld: Boolean) {
            asked += if (isHeld) "$key held" else "$key"
        }

        override fun setMenuOpen(isOpen: Boolean) {
            asked += "menu $isOpen"
        }
    }
    private var block by mutableStateOf<RemoteBlock?>(null)
    private var isMenuOpen by mutableStateOf(false)
    private var isShown by mutableStateOf(true)

    private fun show() = screen.setContent {
        if (isShown) RemoteKeys(Remote(block, isMenuOpen, controls), KeySize.LargeTile, Modifier.size(360.dp, 250.dp))
    }

    private fun key(name: String) = screen.onNode((hasText(name) or hasContentDescription(name)) and hasClickAction())

    private fun TouchInjectionScope.hold() = down(center)

    /** Half a pause past the first of the presses. */
    private fun waitForHold(presses: Int) {
        screen.mainClock.advanceTimeBy(LONG_PRESS + PAUSE * (presses - 1) + PAUSE / 2)
    }

    @Test
    fun `every key asks for its own`() {
        show()
        val names = listOf("Info", "CH Level", "Option", "Up", "Down", "Left", "Right", "Enter", "Back", "Setup")
        names.forEach { key(it).performClick() }
        val keys = listOf("INFO", "CHANNEL_LEVEL", "OPTIONS", "UP", "DOWN", "LEFT", "RIGHT", "ENTER", "BACK")
        assertEquals(keys + "menu true", asked)
    }

    @Test
    fun `setup is on while the menu is open, and closes it`() {
        show()
        key("Setup").assertIsOff()
        isMenuOpen = true
        key("Setup").assertIsOn().performClick()
        assertEquals(listOf("menu false"), asked)
    }

    @Test
    fun `a held direction goes on calmly until the finger is gone, however it moved`() {
        show()
        key("Down").performTouchInput { hold() }
        screen.mainClock.advanceTimeBy(LONG_PRESS - 50)
        assertEquals(emptyList<String>(), asked)
        screen.mainClock.advanceTimeBy(50 + PAUSE * 2 + PAUSE / 2)
        assertEquals(List(3) { "DOWN held" }, asked)
        key("Down").performTouchInput { moveBy(Offset(width.toFloat(), 0f)) }
        screen.mainClock.advanceTimeBy(PAUSE)
        assertEquals(4, asked.size)
        key("Down").performTouchInput { up() }
        screen.mainClock.advanceTimeBy(PAUSE * 8)
        assertEquals("letting go is no further press", 4, asked.size)
    }

    @Test
    fun `a held direction let go where it was is not pressed once more`() {
        show()
        key("Down").performTouchInput { hold() }
        waitForHold(presses = 2)
        key("Down").performTouchInput { up() }
        screen.waitForIdle()
        assertEquals(List(2) { "DOWN held" }, asked)
    }

    @Test
    fun `any other key held is pressed once, when it is let go`() {
        show()
        key("Enter").performTouchInput { hold() }
        waitForHold(presses = 4)
        assertEquals(emptyList<String>(), asked)
        key("Enter").performTouchInput { up() }
        screen.waitForIdle()
        assertEquals(listOf("ENTER"), asked)
    }

    @Test
    fun `a held key ends with the keys and with the connection`() {
        val ends: List<Pair<() -> Unit, () -> Unit>> = listOf(
            { isShown = false } to { isShown = true },
            { block = RemoteBlock.NotConnected } to { block = null }
        )
        show()
        for ((end, begin) in ends) {
            key("Up").performTouchInput { hold() }
            waitForHold(presses = 2)
            assertEquals(2, asked.size)
            end()
            screen.waitForIdle()
            screen.mainClock.advanceTimeBy(PAUSE * 8)
            assertEquals(2, asked.size)
            begin()
            screen.waitForIdle()
            screen.onNode(hasContentDescription("Up")).performTouchInput { cancel() }
            asked.clear()
        }
    }

    @Test
    fun `while no key is taken all of them say why`() {
        show()
        for ((reason, text) in listOf(
            RemoteBlock.NotConnected to "Receiver not connected",
            RemoteBlock.ReceiverOff to "Receiver is off"
        )) {
            block = reason
            val said = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, text)
            assertEquals(10, screen.onAllNodes(said).fetchSemanticsNodes().size)
            for (name in listOf("Up", "Enter", "Setup")) key(name).assertIsNotEnabled().performClick()
        }
        assertEquals(emptyList<String>(), asked)
    }

    @Test
    fun `a receiver not known to be on takes no key`() {
        assertEquals(null, RemoteBlock.of(isConnected = true, power = true))
        assertEquals(RemoteBlock.ReceiverOff, RemoteBlock.of(isConnected = true, power = false))
        assertEquals(RemoteBlock.ReceiverOff, RemoteBlock.of(isConnected = true, power = null))
        assertEquals(RemoteBlock.NotConnected, RemoteBlock.of(isConnected = false, power = true))
    }

    @Test
    fun `a screen reader goes through the directions one after the other`() {
        show()
        val keys = screen.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.TraversalIndex))
            .fetchSemanticsNodes()
            .sortedBy { it.config[SemanticsProperties.TraversalIndex] }
        assertTrue(keys.all { SemanticsActions.OnClick in it.config })
        val names = keys.map { node ->
            node.config.getOrElse(SemanticsProperties.ContentDescription) {
                node.config[SemanticsProperties.Text].map { it.text }
            }.single()
        }
        assertEquals(
            listOf("Info", "CH Level", "Option", "Up", "Down", "Left", "Right", "Enter", "Back", "Setup"),
            names
        )
    }

    private companion object {
        /** Milliseconds, as Android counts a long press in these tests. */
        const val LONG_PRESS = 400L

        /** At most four a second. */
        const val PAUSE = 250L
    }
}
