package io.github.varitras.denoncontrol.ui.remote

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.AppScreen
import io.github.varitras.denoncontrol.ui.LIVING_ROOM
import io.github.varitras.denoncontrol.ui.home.textProblems
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val TURNED = "w604dp-h360dp-land-xhdpi"

/** The whole remote control from the button above every start page. */
@RunWith(RobolectricTestRunner::class)
class RemoteSheetTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)
    private val inSheet = hasAnyAncestor(isRoot() and SemanticsMatcher("is a sheet") { isSheet(it.children) })

    private fun isSheet(nodes: List<SemanticsNode>): Boolean =
        nodes.any { SemanticsProperties.PaneTitle in it.config || isSheet(it.children) }

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun start(view: ReceiverView = Scenes.film) {
        show(link)
        tell(view)
    }

    private fun open(name: String = "Remote") {
        screen.onNode(hasContentDescription(name) and hasClickAction()).performClick()
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun key(name: String) =
        screen.onNode((hasText(name) or hasContentDescription(name)) and hasClickAction() and inSheet)

    private fun pressEveryKey() {
        val names = listOf("Info", "CH Level", "Option", "Up", "Down", "Left", "Right", "Enter", "Back", "Setup")
        names.forEach { key(it).assertIsDisplayed().performClick() }
        screen.waitForIdle()
        val keys = listOf("INFO", "CHANNEL_LEVEL", "OPTIONS", "UP", "DOWN", "LEFT", "RIGHT", "ENTER", "BACK")
        assertEquals(keys.map { "key $it" } + "menu true", link.calls)
    }

    @Test
    fun `it opens above every start page and takes every key`() {
        start()
        for (page in PageId.entries) {
            screen.runOnIdle { home.turnTo(page) }
            screen.waitForIdle()
            open()
            pressEveryKey()
            screen.runOnIdle { home.closeSheet() }
        }
    }

    @Test
    @Config(qualifiers = TURNED)
    fun `on a turned phone all of it is on the screen`() {
        start()
        open()
        pressEveryKey()
        screen.onNode(hasContentDescription("Volume") and inSheet).assertIsDisplayed()
    }

    /** They used to leave more than half of the screen to the page behind them. */
    @Test
    fun `its keys fill most of the screen`() {
        start()
        open()
        val height = key("Enter").getUnclippedBoundsInRoot().run { bottom - top }
        assertTrue("$height", height >= 100.dp)
        listOf("Info", "Setup").forEach { key(it).assertIsDisplayed() }
        screen.onNode(hasContentDescription("Volume") and inSheet).assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `on a small phone all of it is on the screen`() {
        start()
        open()
        pressEveryKey()
        screen.onNode(hasContentDescription("Volume") and inSheet).assertIsDisplayed()
    }

    @Test
    fun `the volume can be set while it is open`() {
        start()
        open()
        screen.onNode(hasContentDescription("Volume") and inSheet)
            .performSemanticsAction(SemanticsActions.SetProgress) { it(-30f) }
        screen.waitForIdle()
        assertEquals("volume -30.0", link.calls.last())
    }

    @Test
    fun `a finger downwards closes it`() {
        start()
        open()
        screen.onNode(hasText("Remote") and inSheet).performTouchInput { swipeDown(endY = 2_000f) }
        screen.waitForIdle()
        assertEquals(null, home.state.value.sheet)
    }

    @Test
    fun `in standby and without a connection it says why no key is taken`() {
        start()
        open()
        key("Up").assertIsEnabled()
        tell(Scenes.film.run { copy(main = main.copy(power = false)) })
        screen.onNodeWithText("Receiver is off").assertIsDisplayed()
        key("Up").assertIsNotEnabled()
        tell(Scenes.film.copy(connection = Connection.Waiting(5_000u)))
        screen.onNodeWithText("Receiver not connected").assertIsDisplayed()
        key("Setup").assertIsNotEnabled().performClick()
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `it opens before a receiver told anything`() {
        show(link)
        screen.waitForIdle()
        screen.onNodeWithContentDescription("Remote").performClick()
        screen.waitForIdle()
        screen.onNodeWithText("Receiver not connected").assertIsDisplayed()
    }

    private fun assertLegible() {
        start()
        tell(Scenes.film.copy(menuOpen = true))
        open("Fernbedienung")
        val sheet = screen.onNode(isRoot() and SemanticsMatcher("is a sheet") { isSheet(it.children) }, true)
        assertEquals(emptyList<String>(), sheet.fetchSemanticsNode().textProblems())
    }

    @Test
    @Config(qualifiers = "de-w320dp-h700dp-xhdpi", fontScale = 2f)
    fun `large type on the narrowest phone cuts nothing off`() = assertLegible()

    @Test
    @Config(qualifiers = "de-$TURNED", fontScale = 2f)
    fun `nor on a turned phone`() = assertLegible()
}
