package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.textProblems
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private val PHONE = DpSize(411.dp, 891.dp)
private val TABLET = DpSize(800.dp, 1280.dp)
private val TURNED_TABLET = DpSize(1280.dp, 800.dp)
private const val TITLE = "Paper Boats"

/** The library with what plays beside it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1280dp-h1280dp-hdpi")
class TabletLibraryTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)
    private val song = Scenes.music.run { copy(playing = playing?.copy(queueComplete = true)) }

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.goOnline(view) }
        screen.waitForIdle()
    }

    private fun turnTo(page: String) {
        screen.onNode(hasText(page) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private fun openLibrary(size: DpSize, view: ReceiverView = song, fontScale: Float = 1f, name: String = "Library") {
        window = size
        show(link, fontScale = fontScale)
        tell(view)
        turnTo(name)
        link.calls.clear()
    }

    private val close get() = screen.onNodeWithContentDescription("Close the player")
    private val queue get() = screen.onNode(hasContentDescription("Queue") and hasClickAction())
    private val list get() = screen.onNode(hasScrollAction() and hasAnyAncestor(isDialog()))

    private fun openQueue() {
        queue.performClick()
        screen.waitForIdle()
        list.assertExists()
    }

    private fun turnToMusic() {
        screen.runOnIdle { home.turnTo(PageId.Music) }
        turnTo("Start")
    }

    @Test
    fun `the player stands beside the list, without the ways it does not need`() {
        openLibrary(TURNED_TABLET)
        val title = screen.onNode(hasText("Library") and isHeading()).getUnclippedBoundsInRoot()
        val shuffle = screen.onNodeWithContentDescription("Shuffle").getUnclippedBoundsInRoot()
        // Each has half of what the pages at the side leave.
        assertTrue("$title, $shuffle", title.right <= 680.dp && shuffle.left >= 680.dp)
        val lastTab = screen.onNode(hasText("Services") and isSelectable()).getUnclippedBoundsInRoot()
        assertEquals("$lastTab", 680f - 16 - 4, lastTab.right.value, 2f)
        val button = queue.getUnclippedBoundsInRoot()
        assertEquals((title.top + title.bottom).value / 2, (button.top + button.bottom).value / 2, 1.5f)
        close.assertDoesNotExist()
        screen.onNode(hasContentDescription("Library") and hasClickAction()).assertDoesNotExist()
        screen.onNodeWithContentDescription("Next").performClick()
        assertEquals(listOf("playback ${PlaybackTask.Next}"), link.calls)
    }

    @Test
    fun `without a title the list has the page to itself`() {
        openLibrary(TURNED_TABLET, Scenes.film)
        queue.assertDoesNotExist()
        val volume = screen.onNodeWithContentDescription("Volume").getUnclippedBoundsInRoot()
        assertTrue("$volume", volume.right - volume.left < 600.dp)
        tell(Scenes.waitingForMusic)
        queue.assertDoesNotExist()
        tell(song)
        queue.assertIsDisplayed()
        tell(song.copy(main = song.main.copy(power = false)))
        queue.assertDoesNotExist()
    }

    @Test
    fun `the tile still leads to the player over the whole screen`() {
        openLibrary(TURNED_TABLET)
        turnToMusic()
        tap(TITLE)
        close.assertIsDisplayed()
        screen.onNode(hasContentDescription("Library") and hasClickAction()).performClick()
        screen.waitForIdle()
        close.assertDoesNotExist()
        queue.assertIsDisplayed()
    }

    @Test
    fun `a station is saved from beside the library, too`() {
        openLibrary(TURNED_TABLET, Scenes.station)
        screen.onNodeWithContentDescription("Save the station as a favourite").performClick()
        screen.waitForIdle()
        assertTrue(link.calls.toString(), link.calls.any { it.startsWith("save") })
    }

    @Test
    fun `a lost connection is told once, beside the player`() {
        openLibrary(TURNED_TABLET)
        screen.runOnIdle { link.report(song.copy(connection = Connection.Waiting(5_000u))) }
        screen.waitForIdle()
        assertTrue(screen.onNodeWithText("Receiver not reachable").getUnclippedBoundsInRoot().right <= 680.dp)
        queue.assertIsDisplayed()
    }

    @Test
    fun `the library keeps the chosen colour with the player beside it`() {
        openLibrary(TURNED_TABLET)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        val navigation = Navigation(Page.Library)
        assertFalse(showsMusic(home.state.value, navigation))
        navigation.show(Page.Start)
        assertTrue(showsMusic(home.state.value, navigation))
        navigation.show(Page.Library)
        navigation.openPlayer()
        assertTrue(showsMusic(home.state.value, navigation))
    }

    @Test
    fun `the queue stays open as long as there is a player, and does not come back by itself`() {
        openLibrary(TURNED_TABLET)
        openQueue()
        resize(TABLET)
        list.assertExists()
        resize(PHONE)
        list.assertDoesNotExist()
        resize(TURNED_TABLET)
        queue.assertIsDisplayed()
        list.assertDoesNotExist()
    }

    @Test
    fun `the queue goes with the title and does not come back with the next`() {
        openLibrary(TURNED_TABLET)
        openQueue()
        tell(Scenes.waitingForMusic)
        tell(song)
        queue.assertIsDisplayed()
        list.assertDoesNotExist()
    }

    @Test
    fun `over the player of the whole screen the queue stays open in every size`() {
        openLibrary(PHONE)
        turnToMusic()
        tap(TITLE)
        openQueue()
        for (size in listOf(TURNED_TABLET, PHONE)) {
            resize(size)
            list.assertExists()
            close.assertExists()
        }
    }

    @Test
    fun `a title dragged while the window changes stays where it was`() {
        openLibrary(TURNED_TABLET)
        openQueue()
        val row = screen.onNode(hasText("Title 3") and hasClickAction()).fetchSemanticsNode().boundsInRoot
        val origin = list.fetchSemanticsNode().positionInRoot
        list.performTouchInput {
            down(Offset(row.right - row.height / 2, row.center.y) - origin)
            repeat(10) { moveBy(Offset(0f, row.height / 5)) }
        }
        screen.waitForIdle()
        fun top(number: Int) =
            screen.onNode(hasText("Title $number") and hasClickAction()).fetchSemanticsNode().positionInRoot.y
        assertTrue("on its way", top(4) < top(3))
        resize(TABLET)
        assertTrue(top(3) < top(4))
        assertEquals(emptyList<String>(), link.calls.filter { "Move" in it })
    }

    private fun assertLegible(size: DpSize, fontScale: Float) {
        openLibrary(size, fontScale = fontScale, name = "Bibliothek")
        val problems = screen.onRoot(useUnmergedTree = true).fetchSemanticsNode().textProblems()
            .filterNot { "leaves its tile" in it || "lies over" in it }
        assertEquals(problems.joinToString("\n"), 0, problems.size)
        val right = screen.onRoot().getUnclippedBoundsInRoot().left + size.width
        for (button in listOf("Zufall", "Weiter", "Wiederholen")) {
            val place = screen.onNodeWithContentDescription(button).performScrollTo().assertIsDisplayed()
                .getUnclippedBoundsInRoot()
            assertTrue("$button at $place", place.right <= right && place.bottom - place.top >= 39.dp)
            assertTrue("$button at $place", place.right - place.left >= 39.dp)
        }
    }

    @Test
    @Config(qualifiers = "+de")
    fun `in the narrowest column all of the player can be read and reached`() =
        assertLegible(DpSize(700.dp, 900.dp), 2f)

    @Test
    @Config(qualifiers = "+de")
    fun `and in the lowest window`() = assertLegible(DpSize(780.dp, 480.dp), 1f)

    @Test
    @Config(qualifiers = "+de")
    fun `and where the column is wider than high`() = assertLegible(DpSize(1000.dp, 480.dp), 1f)

    @Test
    @Config(qualifiers = "+de")
    fun `and there in the largest type`() = assertLegible(DpSize(780.dp, 480.dp), 2f)
}
