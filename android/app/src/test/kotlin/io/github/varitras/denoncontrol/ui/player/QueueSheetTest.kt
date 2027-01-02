package io.github.varitras.denoncontrol.ui.player

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isPopup
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.RefusalReason
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.queueItem
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.AppScreen
import io.github.varitras.denoncontrol.ui.LIVING_ROOM
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The queue over the player of the whole app: eight titles, of which the second plays. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w411dp-h891dp")
class QueueSheetTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)
    private val edits get() = link.calls.filterNot { it == "more queue" }

    private fun tell(change: PlayingView.() -> PlayingView) {
        screen.runOnIdle {
            link.goOnline(Scenes.music.run { copy(playing = playing?.copy(queueComplete = true)?.change()) })
        }
        screen.waitForIdle()
    }

    /** Another client took the first title out. */
    private fun PlayingView.withoutFirst() =
        copy(queue = queue.drop(1).map { it.copy(id = it.id - 1) }, queueRevision = 2u)

    private fun openQueue() {
        show(link)
        tell { this }
        screen.runOnIdle { home.turnTo(PageId.Music) }
        screen.waitForIdle()
        tap("Paper Boats")
        screen.onNodeWithContentDescription("Queue").performClick()
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun row(number: Int) = screen.onNode(hasText("Title $number") and hasClickAction())

    private val isInMenu = hasAnyAncestor(isPopup())

    private fun openMenu(number: Int) {
        screen.onNodeWithContentDescription("More about Title $number").performClick()
        screen.waitForIdle()
    }

    private fun choose(text: String) {
        screen.onNode(hasText(text) and isInMenu).performClick()
        screen.waitForIdle()
    }

    private val list get() = screen.onNode(hasScrollAction() and hasAnyAncestor(isDialog()))

    /** The titles in the order they stand in, top first. */
    private fun order(): List<Int> = (1..8).sortedBy { row(it).fetchSemanticsNode().positionInRoot.y }

    private val inOrder = (1..8).toList()

    /** Takes the title by its handle and moves it by so many rows. */
    private fun drag(number: Int, rows: Float) {
        val place = row(number).fetchSemanticsNode().boundsInRoot
        val origin = list.fetchSemanticsNode().positionInRoot
        list.performTouchInput {
            down(Offset(place.right - place.height / 2, place.center.y) - origin)
            repeat(DRAG_STEPS) { moveBy(Offset(0f, rows * place.height / DRAG_STEPS)) }
        }
        screen.waitForIdle()
    }

    private fun letGo() {
        list.performTouchInput { up() }
        screen.waitForIdle()
    }

    @Test
    fun `a tap plays a title`() {
        openQueue()
        row(3).performClick()
        assertEquals(listOf("${QueueEdit.Play(3)} on 1"), edits)
    }

    @Test
    fun `the menu of a title plays, moves and removes it`() {
        openQueue()
        val entries = listOf(
            "Play now" to QueueEdit.Play(5),
            "Play next" to QueueEdit.PlayNext(5),
            "Add to the end" to QueueEdit.MoveToEnd(5),
            "Remove" to QueueEdit.Remove(5)
        )
        entries.forEachIndexed { index, (text, edit) ->
            openMenu(5)
            choose(text)
            assertEquals("$edit on ${index + 1}", edits.last())
            tell { copy(queueRevision = (index + 2).toULong()) }
        }
        assertEquals(entries.size, edits.size)
    }

    @Test
    fun `what the receiver says a title cannot do is missing in its menu`() {
        openQueue()
        tell { copy(queue = queue.map { it.copy(canPlayNext = false, canMoveToEnd = it.id != 8L) }) }
        openMenu(8)
        screen.onNode(hasText("Play now") and isInMenu).assertExists()
        for (missing in listOf("Play next", "Add to the end")) screen.onNodeWithText(missing).assertDoesNotExist()
    }

    @Test
    fun `a title let go in another place is moved with one order and stays there`() {
        openQueue()
        link.queueAnswers = mutableListOf()
        drag(5, rows = -2f)
        val moved = listOf(1, 2, 5, 3, 4, 6, 7, 8)
        assertEquals(moved, order())
        assertEquals("nothing before it is let go", emptyList<String>(), edits)
        letGo()
        assertEquals(listOf("${QueueEdit.Move(5, 3)} on 1"), edits)
        assertEquals(moved, order())
        row(1).assertIsNotEnabled()
        drag(1, rows = 3f)
        letGo()
        assertEquals("no second one while the receiver works", 1, edits.size)
    }

    @Test
    fun `a title can be moved down as well`() {
        openQueue()
        drag(3, rows = 2f)
        letGo()
        assertEquals(listOf("${QueueEdit.Move(3, 5)} on 1"), edits)
    }

    @Test
    fun `a refused move goes back and is explained`() {
        openQueue()
        link.outcome = CommandOutcome.Refused(RefusalReason.ListChanged)
        drag(5, rows = -2f)
        letGo()
        assertEquals(inOrder, order())
        val said = screen.onNodeWithText("The queue has changed.").assertIsDisplayed().fetchSemanticsNode()
        assertTrue("read aloud", SemanticsProperties.LiveRegion in said.config)
        row(1).assertIsEnabled()
    }

    @Test
    fun `a title let go where it was is not moved`() {
        openQueue()
        drag(5, rows = 0.3f)
        letGo()
        drag(5, rows = -2f)
        val height = row(1).fetchSemanticsNode().size.height
        list.performTouchInput { moveBy(Offset(0f, 2f * height)) }
        letGo()
        assertEquals(inOrder, order())
        assertEquals(emptyList<String>(), edits)
    }

    @Test
    fun `a tap on the handle does not play the title`() {
        openQueue()
        drag(5, rows = 0f)
        letGo()
        assertEquals(emptyList<String>(), edits)
    }

    @Test
    fun `a drag ends without an order when another queue comes`() {
        openQueue()
        drag(5, rows = -2f)
        tell { withoutFirst() }
        letGo()
        assertEquals(emptyList<String>(), edits)
    }

    @Test
    fun `a drag goes on when the queue only got longer, and counts for the newest`() {
        openQueue()
        drag(5, rows = -2f)
        tell { copy(queue = queue + queueItem(9), queueRevision = 2u) }
        letGo()
        assertEquals(listOf("${QueueEdit.Move(5, 3)} on 2"), edits)
    }

    @Test
    fun `another title that plays does not end a drag`() {
        openQueue()
        drag(5, rows = -2f)
        tell { copy(queue = queue.map { it.copy(isCurrent = it.id == 3L) }) }
        letGo()
        assertEquals(1, edits.size)
    }

    @Test
    fun `held at the lower edge the list moves on`() {
        openQueue()
        tell { copy(queue = (1..40).map(::queueItem)) }
        val place = row(2).fetchSemanticsNode().boundsInRoot
        val edge = list.fetchSemanticsNode().boundsInRoot
        screen.mainClock.autoAdvance = false
        list.performTouchInput {
            down(Offset(place.right - place.height / 2, place.center.y) - edge.topLeft)
            repeat(DRAG_STEPS) { moveBy(Offset(0f, (edge.bottom - place.center.y) / DRAG_STEPS)) }
        }
        screen.mainClock.advanceTimeBy(3_000)
        list.performTouchInput { up() }
        screen.mainClock.autoAdvance = true
        screen.waitForIdle()
        val moved = checkNotNull(Regex("to=(\\d+)").find(edits.single())).groupValues[1].toInt()
        val visible = (edge.height / place.height).toInt()
        assertTrue("$edits, while $visible fit", moved > visible + 2)
    }

    @Test
    fun `a screen reader moves a title up and down`() {
        openQueue()
        fun actions(number: Int) =
            row(number).fetchSemanticsNode().config.getOrNull(SemanticsActions.CustomActions).orEmpty()
        assertEquals(listOf("Move down"), actions(1).map { it.label })
        assertEquals(listOf("Move up"), actions(8).map { it.label })
        val up = actions(4).single { it.label == "Move up" }
        screen.runOnIdle { up.action() }
        tell { copy(queueRevision = 2u) }
        val down = actions(4).single { it.label == "Move down" }
        screen.runOnIdle { down.action() }
        assertEquals(listOf("${QueueEdit.Move(4, 3)} on 1", "${QueueEdit.Move(4, 5)} on 2"), edits)
    }

    private fun assertLocked() {
        row(3).assertIsNotEnabled()
        for (name in listOf("More about Title 3", "Clear the queue", "Save as a playlist")) {
            screen.onNodeWithContentDescription(name).assertIsNotEnabled()
        }
        drag(5, rows = -2f)
        letGo()
        assertEquals(emptyList<String>(), edits)
    }

    @Test
    fun `an old queue cannot be changed`() {
        openQueue()
        tell { copy(queueStale = true) }
        assertLocked()
    }

    @Test
    fun `without a connection the queue cannot be changed`() {
        openQueue()
        screen.runOnIdle { link.report(Scenes.music.copy(connection = Connection.Connecting)) }
        screen.waitForIdle()
        link.calls.clear()
        assertLocked()
    }

    @Test
    fun `an open menu closes when another queue comes`() {
        openQueue()
        openMenu(5)
        tell { copy(queue = queue + queueItem(9)) }
        screen.onNode(hasText("Remove") and isInMenu).assertExists()
        tell { withoutFirst() }
        screen.onNodeWithText("Remove").assertDoesNotExist()
    }

    @Test
    fun `the queue is cleared after a question and closes once it is empty`() {
        openQueue()
        link.queueAnswers = mutableListOf()
        screen.onNodeWithContentDescription("Clear the queue").performClick()
        screen.waitForIdle()
        assertEquals(emptyList<String>(), edits)
        tap("Clear")
        assertEquals(listOf("${QueueEdit.Clear} on 1"), edits)
        row(1).assertExists()
        screen.runOnIdle { link.queueAnswers?.single()?.complete(CommandOutcome.Confirmed) }
        tell { copy(queue = emptyList(), queueTotal = 0u, queueRevision = 2u) }
        screen.onNodeWithText("Titles: 0").assertDoesNotExist()
        screen.onNodeWithContentDescription("Close the player").assertExists()
    }

    @Test
    fun `the question about the whole queue goes with every new queue`() {
        openQueue()
        screen.onNodeWithContentDescription("Clear the queue").performClick()
        screen.waitForIdle()
        screen.onNodeWithText("Clear the queue?").assertExists()
        tell { copy(queueRevision = 2u) }
        screen.onNodeWithText("Clear the queue?").assertDoesNotExist()
        assertEquals(emptyList<String>(), edits)
    }

    @Test
    fun `a playlist is named without the spaces around it`() {
        val saved = mutableListOf<String>()
        playlistEntry(saved::add) {}.run {
            confirm()
            type(" Evening ")
            confirm()
        }
        assertEquals(listOf("Evening"), saved)
    }

    private companion object {
        const val DRAG_STEPS = 12
    }
}
