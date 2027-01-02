package io.github.varitras.denoncontrol.ui.player

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasStateDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.PlayingState
import io.github.varitras.denoncontrol.core.PlayingView
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.AppScreen
import io.github.varitras.denoncontrol.ui.LIVING_ROOM
import io.github.varitras.denoncontrol.ui.slideTo
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Of a title of three minutes that stands at the first. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w411dp-h891dp-hdpi")
class PlaybackTimelineTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)
    private val answers = mutableListOf<CompletableDeferred<CommandOutcome>>()

    /** Paused, so that the time shown does not depend on how long the test takes. */
    private fun song(change: PlayingView.() -> PlayingView = { this }): ReceiverView = Scenes.music.run {
        copy(playing = playing?.copy(state = PlayingState.PAUSED)?.change())
    }

    private val isBar = hasContentDescription("Position")
    private val bar: SemanticsNodeInteraction get() = screen.onNode(isBar)

    @Before
    fun holdAnswers() {
        link.seekAnswers = answers
    }

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.goOnline(view) }
        screen.waitForIdle()
    }

    private fun openPlayer(view: ReceiverView = song(), fontScale: Float = 1f) {
        show(link, fontScale = fontScale)
        tell(view)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        screen.waitForIdle()
        screen.onNodeWithText("Paper Boats").performClick()
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun touch(gesture: TouchInjectionScope.() -> Unit) {
        bar.performTouchInput(gesture)
        screen.waitForIdle()
    }

    private fun TouchInjectionScope.at(part: Float) = Offset(width * part, centerY)

    private fun assertShows(time: String) {
        bar.assert(hasStateDescription("$time of 3:00"))
    }

    private fun answer(outcome: CommandOutcome) {
        screen.runOnIdle { answers.last().complete(outcome) }
        screen.waitForIdle()
    }

    @Test
    fun `dragging shows target and time, and is sent once when the finger lets go`() {
        openPlayer()
        assertShows("1:00")
        touch {
            down(at(1f / 3))
            for (part in listOf(0.4f, 0.5f, 0.75f)) moveTo(at(part))
        }
        assertShows("2:15")
        assertEquals("the finger is still there", emptyList<String>(), link.calls)
        touch { up() }
        assertEquals(listOf("seek in 1 to 135000"), link.calls)
    }

    @Test
    fun `a tap jumps there`() {
        openPlayer()
        touch { click(at(0.5f)) }
        assertEquals(listOf("seek in 1 to 90000"), link.calls)
        assertShows("1:30")
    }

    @Test
    fun `the target stays until the receiver tells it`() {
        openPlayer()
        touch { click(at(0.5f)) }
        tell(song { copy(shuffle = true) })
        assertShows("1:30")
        answer(CommandOutcome.Confirmed)
        assertShows("1:30")
        tell(song { copy(positionMs = 91_000u) })
        assertShows("1:31")
    }

    private fun drawNext() {
        screen.mainClock.advanceTimeByFrame()
        screen.waitForIdle()
    }

    /** One picture of the old place would be seen as a jerk. */
    @Test
    fun `not even one picture shows the old place again`() {
        openPlayer()
        screen.mainClock.autoAdvance = false
        bar.performTouchInput {
            down(at(1f / 3))
            moveTo(at(0.5f))
        }
        repeat(FRAMES) { drawNext() }
        assertShows("1:30")
        bar.performTouchInput { up() }
        repeat(FRAMES) {
            drawNext()
            assertShows("1:30")
        }
        screen.runOnUiThread { link.goOnline(song { copy(positionMs = 90_000u) }) }
        repeat(FRAMES) {
            drawNext()
            assertShows("1:30")
        }
    }

    @Test
    fun `a jump that is refused goes back and says so`() {
        openPlayer()
        touch { click(at(0.5f)) }
        answer(CommandOutcome.NotConfirmed)
        assertShows("1:00")
        screen.onNodeWithText("The receiver did not confirm.").assertIsDisplayed()
    }

    @Test
    fun `a drag ends with its title, and the finger that stays moves nothing`() {
        openPlayer()
        touch {
            down(at(1f / 3))
            moveTo(at(0.75f))
        }
        tell(song { copy(titleNumber = 2u, positionMs = 5_000u) })
        assertShows("0:05")
        touch {
            moveTo(at(0.9f))
            up()
        }
        assertShows("0:05")
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a drag ends when the receiver takes no jump any more`() {
        openPlayer()
        touch {
            down(at(1f / 3))
            moveTo(at(0.75f))
        }
        tell(song { copy(canSeek = false) })
        screen.onNode(isBar).assertDoesNotExist()
        tell(song())
        assertShows("1:00")
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a finger that scrolls the page does not jump`() {
        openPlayer()
        touch {
            down(center)
            moveBy(Offset(0f, -height * 2f))
            up()
        }
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a title that takes no jump looks as before`() {
        openPlayer(song { copy(canSeek = false) })
        screen.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress) and isBar).assertDoesNotExist()
        screen.onNode(hasStateDescription("1:00 of 3:00")).performTouchInput { click(center) }
        assertEquals(emptyList<String>(), link.calls)
    }

    /** The receiver says that it takes jumps a moment after the title. */
    @Test
    fun `nothing moves when the knob appears`() {
        openPlayer(song { copy(canSeek = false) })
        val places = {
            listOf("Previous", "Play").map { screen.onNodeWithContentDescription(it).getUnclippedBoundsInRoot() }
        }
        val before = places()
        tell(song())
        bar.assertIsDisplayed()
        assertEquals(before, places())
    }

    @Test
    fun `a screen reader goes ten seconds at a time`() {
        openPlayer()
        val range = bar.fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo]
        val step = (range.range.endInclusive - range.range.start) / (range.steps + 1)
        bar.slideTo(range.current + step)
        screen.waitForIdle()
        assertShows("1:10")
        answer(CommandOutcome.Confirmed)
        bar.slideTo(70_000 + step)
        answer(CommandOutcome.Confirmed)
        bar.slideTo(80_000 - step)
        assertEquals(listOf(70, 80, 70).map { "seek in 1 to ${it}000" }, link.calls)
    }

    @Test
    fun `there is room for a finger`() {
        openPlayer()
        bar.assertHeightIsAtLeast(48.dp)
    }

    @Test
    fun `large text has its place below the bar`() {
        openPlayer(fontScale = 2f)
        bar.performScrollTo().assertHeightIsAtLeast(48.dp)
        val texts = listOf("1:00", "3:00").map {
            screen.onNodeWithText(it, useUnmergedTree = true).getUnclippedBoundsInRoot()
        }
        val whole = bar.getUnclippedBoundsInRoot()
        assertTrue(texts.all { it.bottom <= whole.bottom && it.top >= whole.top })
        touch { click(at(0.5f)) }
        assertShows("1:30")
    }

    @Test
    fun `beside the library it works the same`() {
        window = DpSize(800.dp, 800.dp)
        show(link)
        tell(song())
        screen.onNode(hasText("Library") and isSelectable()).performClick()
        screen.waitForIdle()
        link.calls.clear()
        touch { click(at(0.5f)) }
        assertEquals(listOf("seek in 1 to 90000"), link.calls.filter { it.startsWith("seek") })
    }
}

/** As many as a jerk could last. */
private const val FRAMES = 5
