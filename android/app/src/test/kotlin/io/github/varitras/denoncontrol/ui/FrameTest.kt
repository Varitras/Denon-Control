package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.textProblems
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val TURNED = "w640dp-h360dp-land-xhdpi"

/** What is left where the camera lies in the screen. */
private const val TURNED_WITH_CAMERA = "w604dp-h360dp-land-xhdpi"
private const val TABLET = "w800dp-h1280dp-xhdpi"
private const val TURNED_TABLET = "w1280dp-h800dp-land-xhdpi"

/** Where volume, pages and tiles stand on screens of other shapes than an upright phone. */
@RunWith(RobolectricTestRunner::class)
class FrameTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun start(view: ReceiverView = Scenes.film) {
        show(link)
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
        link.calls.clear()
    }

    private val whole get() = screen.onRoot().getUnclippedBoundsInRoot()
    private val volume get() = screen.onNodeWithContentDescription("Volume").getUnclippedBoundsInRoot()

    /** The part of the page the tiles scroll in. */
    private val tiles: DpRect
        get() {
            val scrolls = SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange)
            return screen.onNode(scrolls and hasAnyDescendant(hasText("Picture"))).getUnclippedBoundsInRoot()
        }

    private fun navigation(label: String) = screen.onNode(
        hasText(label) and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
    )

    @Test
    fun `sizes lead to the shape of the frame`() {
        assertEquals(FrameShape.Upright, frameShape(411.dp, 891.dp))
        assertEquals(FrameShape.Upright, frameShape(800.dp, 1280.dp))
        assertEquals("half of a divided phone", FrameShape.Upright, frameShape(411.dp, 400.dp))
        assertEquals(FrameShape.Low, frameShape(640.dp, 360.dp))
        assertEquals(FrameShape.Low, frameShape(891.dp, 411.dp))
        assertEquals(FrameShape.Wide, frameShape(1280.dp, 800.dp))
    }

    @Test
    @Config(qualifiers = TURNED)
    fun `a turned phone leaves most of its height to the tiles`() {
        start()
        assertTrue("$tiles", tiles.height >= 260.dp)
        assertTrue("the volume $volume stands beside the tiles $tiles", volume.left >= tiles.right)
        assertTrue("the volume is upright: $volume", volume.height > volume.width)
        val signal = navigation("Signal").getUnclippedBoundsInRoot()
        assertTrue("the pages $signal stand on the other side", signal.right <= tiles.left)
        navigation("Signal").performClick()
        screen.onNodeWithText("Picture").assertIsDisplayed()
    }

    private fun assertNamesFit() {
        start()
        val problems = screen.onRoot(useUnmergedTree = true).fetchSemanticsNode().textProblems()
        assertEquals(problems.toString(), 0, problems.count { "ends in dots" in it })
    }

    @Test
    @Config(qualifiers = TURNED_WITH_CAMERA)
    fun `on a turned phone the names of receiver and pages fit beside each other`() = assertNamesFit()

    @Test
    @Config(qualifiers = "de-$TURNED_WITH_CAMERA")
    fun `in German, too`() = assertNamesFit()

    @Test
    @Config(qualifiers = TURNED)
    fun `on a turned phone a finger upwards is louder`() {
        start()
        val bar = screen.onNodeWithContentDescription("Volume")
        bar.performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(0f, -height / 98f)) }
            up()
        }
        screen.waitForIdle()
        val asked = link.calls.last { it.startsWith("volume") }.substringAfter(' ').toFloat()
        assertTrue("$asked", asked > checkNotNull(Scenes.film.main.volume))
    }

    @Test
    @Config(qualifiers = TURNED)
    fun `on a turned phone tiles are arranged beside what can be added`() {
        start()
        screen.runOnIdle { home.startArranging() }
        screen.waitForIdle()
        val store = screen.onNodeWithText("Load template").getUnclippedBoundsInRoot()
        val done = screen.onNodeWithText("Done").getUnclippedBoundsInRoot()
        assertTrue("$store beside $done", store.left > done.right)
        screen.onNodeWithText("Data sheet").assertExists()
    }

    private fun assertCentred(bounds: DpRect) {
        assertTrue("$bounds is too wide", bounds.width <= 600.dp)
        // The rail stands on one side only.
        val left = bounds.left - whole.left
        val right = whole.right - bounds.right
        assertTrue("$bounds in $whole", left - right in -1.dp..81.dp)
    }

    @Test
    @Config(qualifiers = TABLET)
    fun `on a tablet tiles and volume stay in the middle`() {
        start()
        assertCentred(tiles)
        assertCentred(volume.copy(right = volume.right + 64.dp))
    }

    @Test
    @Config(qualifiers = TURNED_TABLET)
    fun `on a turned tablet the pages stand at the side`() {
        start()
        assertCentred(tiles)
        assertTrue(navigation("Signal").getUnclippedBoundsInRoot().right <= 81.dp)
        assertTrue("the volume stands below the tiles", volume.top >= tiles.bottom)
    }

    private fun assertPageNamesAreWhole() {
        show(link, fontScale = 2f)
        screen.runOnIdle { link.report(Scenes.film) }
        screen.waitForIdle()
        val isTab = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
        val problems = listOf("Start", "Bibliothek", "Signal", "Klang", "Mehr").flatMap { name ->
            screen.onNode(hasText(name) and hasAnyAncestor(isTab), useUnmergedTree = true)
                .fetchSemanticsNode().textProblems()
        }
        assertEquals(problems.joinToString(), 0, problems.size)
    }

    @Test
    @Config(qualifiers = "de-w360dp-h800dp-xhdpi")
    fun `in the largest type every page is named in full below`() = assertPageNamesAreWhole()

    @Test
    @Config(qualifiers = "de-$TURNED")
    fun `in the largest type every page is named in full at the side`() = assertPageNamesAreWhole()

    private fun openLibrary() {
        start()
        navigation("Library").performClick()
        screen.waitForIdle()
    }

    private val libraryTitle get() = screen.onNode(hasText("Library") and isHeading()).getUnclippedBoundsInRoot()
    private val favourites get() = screen.onNodeWithText("Favourites").getUnclippedBoundsInRoot()

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `on a short upright phone the tabs of the library have the whole width`() {
        openLibrary()
        assertTrue("$favourites below $libraryTitle", favourites.top >= libraryTitle.bottom)
    }

    @Test
    @Config(qualifiers = TURNED)
    fun `on a turned phone the tabs of the library stand beside its name`() {
        openLibrary()
        assertTrue("$favourites beside $libraryTitle", favourites.left >= libraryTitle.right)
        assertTrue("the volume stands beside the library", volume.left >= favourites.right)
    }

    /** As Android tells of a keyboard of this [height] in pixels. */
    private fun showKeyboard(height: Int) {
        val insets = WindowInsetsCompat.Builder()
            .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, height))
            .setVisible(WindowInsetsCompat.Type.ime(), height > 0)
            .build()
        screen.runOnIdle { ViewCompat.dispatchApplyWindowInsets(view, insets) }
        screen.waitForIdle()
    }

    private val favouriteList: DpRect
        get() = screen.onNode(hasScrollAction() and hasAnyDescendant(hasText("No favourites yet")))
            .getUnclippedBoundsInRoot()

    private fun assertOnlyThePageAboveTheKeyboard() {
        openLibrary()
        val whole = favouriteList
        showKeyboard(height = 300)
        val above = screen.onRoot().getUnclippedBoundsInRoot().bottom - with(screen.density) { 300.toDp() }
        val list = favouriteList
        assertEquals("$list ends above the keyboard", above.value, list.bottom.value, 1f)
        screen.onNodeWithContentDescription("Volume").assertDoesNotExist()
        navigation("Library").assertDoesNotExist()
        showKeyboard(height = 0)
        assertEquals(whole, favouriteList)
        navigation("Library").assertIsDisplayed()
    }

    @Test
    fun `a keyboard has only the page above it`() = assertOnlyThePageAboveTheKeyboard()

    @Test
    @Config(qualifiers = TURNED)
    fun `on a turned phone, too`() = assertOnlyThePageAboveTheKeyboard()

    private fun assertMessageKeepsClear() {
        start()
        link.outcome = CommandOutcome.NotConfirmed
        screen.runOnIdle { home.turnTo(PageId.Cinema) }
        screen.onNodeWithContentDescription("Mute").performClick()
        screen.waitForIdle()
        val isSaid = SemanticsMatcher.keyIsDefined(SemanticsProperties.LiveRegion)
        val message = screen.onNode(isSaid and hasAnyDescendant(hasText("The receiver did not confirm.")))
            .getUnclippedBoundsInRoot()
        assertTrue("$message above the tiles $tiles", message.bottom <= tiles.top)
        assertTrue("$message beside the volume $volume", message.bottom <= volume.top || message.right <= volume.left)
    }

    @Test
    fun `a message covers neither the tiles nor the volume`() = assertMessageKeepsClear()

    @Test
    @Config(qualifiers = TURNED)
    fun `nor on a turned phone`() = assertMessageKeepsClear()

    @Test
    fun `the tiles keep their size when the offer to allow loud appears`() {
        start(Scenes.film.run { copy(main = main.copy(volume = -1f)) })
        // As long as the page needs to come to rest.
        screen.mainClock.advanceTimeBy(1_000)
        val picture = screen.onNodeWithText("Picture")
        val before = picture.getUnclippedBoundsInRoot()
        screen.onNodeWithContentDescription("Volume").performTouchInput {
            down(centerLeft)
            repeat(5) { moveBy(Offset(width / 20f, 0f)) }
            up()
        }
        screen.onNodeWithText("Allow loud").assertIsDisplayed()
        assertEquals(before, picture.getUnclippedBoundsInRoot())
    }
}
