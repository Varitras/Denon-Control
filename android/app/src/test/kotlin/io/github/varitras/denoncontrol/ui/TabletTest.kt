package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.equalizer
import io.github.varitras.denoncontrol.receiver.switchSetting
import io.github.varitras.denoncontrol.receiver.withSettings
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.TileKind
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
private val FOLDABLE = DpSize(840.dp, 900.dp)

/** In the signal, and not on a tile. */
private const val IN_SIGNAL = "Colorimetry"
private const val LAST_OF_SIGNAL = "TV on HDMI 2 supports"

/** On a tile, and not in the signal. */
private const val ON_TILE = "Quick select 2"

/** A key the small tile of the remote control does not have. */
private const val KEY = "Info"

/** The columns of windows with more room than a phone; the screen of the test has room for all of them. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w1280dp-h1280dp-hdpi")
class TabletTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun start(size: DpSize, view: ReceiverView = Scenes.film, fontScale: Float = 1f) {
        window = size
        show(link, fontScale = fontScale)
        tell(view)
        link.calls.clear()
    }

    private fun turnTo(page: String) {
        screen.onNode(hasText(page) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    /** The first of that name: tables in the signal have headings, too. */
    private fun heading(text: String) = screen.onAllNodes(hasText(text) and isHeading()).onFirst()

    private val remoteButton get() = screen.onNode(hasContentDescription("Remote") and hasClickAction())

    private val SemanticsNodeInteraction.place get() = getUnclippedBoundsInRoot()

    private fun place(text: String) = screen.onNodeWithText(text).place

    /** What scrolls with the [text] in it. */
    private fun column(text: String): DpRect {
        val scrolls = SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange)
        return screen.onNode(scrolls and hasAnyDescendant(hasText(text))).place
    }

    private val volume get() = screen.onNodeWithContentDescription("Volume").place
    private val mute get() = screen.onNodeWithContentDescription("Mute").place

    private fun assertLevel(one: DpRect, other: DpRect) {
        val middles = (one.top + one.bottom) / 2 to (other.top + other.bottom) / 2
        assertEquals("$one and $other", middles.first.value, middles.second.value, 1.5f)
    }

    @Test
    fun `a turned tablet shows tiles, signal and remote control beside one another`() {
        start(TURNED_TABLET)
        val (tiles, signal) = column(ON_TILE) to column(IN_SIGNAL)
        val keys = place(KEY)
        assertTrue("$tiles, $signal, $keys", tiles.right <= signal.left && signal.right <= keys.left)
        // 1200 dp beside the pages, in parts of 1.25, 1 and 0.8.
        assertEquals(1200 * 1.25f / 3.05f, tiles.width.value, 2f)
        assertEquals(1200 * 1f / 3.05f, signal.width.value, 2f)
        assertLevel(heading(LIVING_ROOM).place, heading("Signal").place)
        assertLevel(heading(LIVING_ROOM).place, heading("Remote").place)
        assertEquals("in line with its tables", signal.left.value + 16, heading("Signal").place.left.value, 1f)
    }

    @Test
    fun `an upright tablet has the remote control below the tiles`() {
        start(TABLET)
        val (tiles, signal) = column(ON_TILE) to column(IN_SIGNAL)
        val keys = place(KEY)
        assertTrue("$keys below $tiles", keys.top >= tiles.bottom && keys.right <= signal.left)
        assertEquals(800 * 1.15f / 2.15f, tiles.width.value, 2f)
        assertEquals(800 * 1f / 2.15f, signal.width.value, 2f)
        remoteButton.assertDoesNotExist()
    }

    @Test
    fun `where the remote control has no place of its own, button and tile stay`() {
        start(FOLDABLE)
        assertTrue(column(ON_TILE).right <= column(IN_SIGNAL).left)
        assertEquals(840 * 1.15f / 2.15f, column(ON_TILE).width.value, 2f)
        screen.onNodeWithText("Enter").assertIsDisplayed()
        remoteButton.performClick()
        screen.waitForIdle()
        screen.onNodeWithText(KEY).assertIsDisplayed()
    }

    @Test
    fun `the volume is as wide as the columns above it`() {
        start(TURNED_TABLET)
        fun assertAsWide(left: DpRect, right: DpRect) {
            assertEquals(left.left.value, volume.left.value, 17f)
            assertEquals(right.right.value, mute.right.value, 20f)
        }
        assertAsWide(column(ON_TILE), place("Option"))
        assertTrue("$volume", mute.right - volume.left > 1150.dp)
        turnTo("More")
        assertTrue("one column, and the volume in the middle: $volume", mute.right - volume.left <= 600.dp)
        turnTo("Sound")
        assertAsWide(column("Cinema EQ"), column(IN_SIGNAL))
    }

    @Test
    fun `beside the signal there is no page of it to turn to`() {
        start(TURNED_TABLET)
        screen.onNode(hasText("Signal") and isSelectable()).assertDoesNotExist()
        repeat(2) {
            screen.onRoot().performTouchInput { swipeLeft(startX = width * 0.3f, endX = width * 0.1f) }
            screen.waitForIdle()
        }
        assertEquals(PageId.Music, home.state.value.page.id)
        assertEquals(PageId.Music, SettingsStore(folder.root).home.page)
    }

    private val leadsToSignal = hasText("Dolby Atmos", substring = true) and hasClickAction() and
        SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)

    @Test
    fun `tiles that lead to the signal elsewhere are no buttons beside it`() {
        start(TURNED_TABLET)
        screen.onAllNodes(leadsToSignal).assertCountEquals(0)
        resize(PHONE)
        screen.onAllNodes(leadsToSignal).assertCountEquals(1)
    }

    @Test
    fun `the remote control beside the tiles takes its tile away, but leaves no page empty`() {
        start(TURNED_TABLET)
        screen.onNodeWithText("Enter").assertIsDisplayed()
        remoteButton.assertDoesNotExist()
        assertTrue("it stays saved", home.state.value.page.tiles.any { it.kind == TileKind.Remote })
        screen.runOnIdle { (TileKind.entries - TileKind.Remote).forEach(home::remove) }
        screen.waitForIdle()
        screen.onAllNodesWithText("Enter").assertCountEquals(2)
        screen.runOnIdle { home.remove(TileKind.Remote) }
        screen.onNodeWithText("Arrange the start page").assertIsDisplayed()
        screen.onNodeWithText("Enter").assertIsDisplayed()
    }

    @Test
    fun `a lost connection is told once, and the values of before stay in their columns`() {
        start(TURNED_TABLET)
        tell(Scenes.film.copy(connection = Connection.Waiting(5_000u)))
        assertTrue(place("Receiver not reachable").right <= column(IN_SIGNAL).left)
        turnTo("Sound")
        assertTrue(place("Receiver not reachable").right <= column(IN_SIGNAL).left)
    }

    @Test
    fun `in standby there is one column`() {
        start(TURNED_TABLET)
        tell(Scenes.film.run { copy(main = main.copy(power = false)) })
        screen.onNodeWithText("Standby").assertIsDisplayed()
        heading("Signal").assertDoesNotExist()
        remoteButton.assertIsDisplayed()
        assertFalse(link.showsHdmiValues)
        assertTrue("$volume", volume.width < 600.dp)
        tell(Scenes.film)
        heading("Signal").assertIsDisplayed()
    }

    @Test
    fun `HDMI values are asked for while the signal is beside the page`() {
        start(TURNED_TABLET)
        screen.runOnIdle { (TileKind.entries - TileKind.QuickSelect).forEach(home::remove) }
        screen.waitForIdle()
        assertTrue("no tile here shows them", link.showsHdmiValues)
        turnTo("More")
        assertFalse(link.showsHdmiValues)
        turnTo("Sound")
        assertTrue(link.showsHdmiValues)
        turnTo("Library")
        assertFalse(link.showsHdmiValues)
        turnTo("Start")
        resize(PHONE)
        assertFalse(link.showsHdmiValues)
    }

    @Test
    fun `the equalizer has the page to itself`() {
        start(
            TURNED_TABLET,
            Scenes.film.copy(equalizer = equalizer()).withSettings(switchSetting(SettingId.GRAPHIC_EQ, isOn = true))
        )
        turnTo("Sound")
        assertLevel(heading("Sound").place, heading("Signal").place)
        assertEquals(column("Cinema EQ").width.value, column(IN_SIGNAL).width.value, 2f)
        turnTo("Room")
        screen.onNodeWithText("Graphic EQ").performScrollTo().performClick()
        screen.waitForIdle()
        screen.onNodeWithText(IN_SIGNAL).assertDoesNotExist()
        assertFalse(link.showsHdmiValues)
        goBack()
        screen.onNodeWithText(IN_SIGNAL).assertIsDisplayed()
    }

    @Test
    fun `the signal page gives way in a wide window and comes back in a narrow one`() {
        start(PHONE)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        turnTo("Signal")
        resize(TURNED_TABLET)
        screen.onNodeWithText("Music").assertIsSelected()
        assertFalse("back leaves the app from here", leadsBack)
        resize(PHONE)
        screen.onNode(hasText("Signal") and isSelectable()).assertIsSelected()
        screen.onNodeWithText(IN_SIGNAL).assertIsDisplayed()
        resize(TABLET)
        screen.onNodeWithText("Music").assertIsSelected()
        assertEquals(PageId.Signal, SettingsStore(folder.root).home.page)
    }

    @Test
    fun `turning to one page less is no turn of the user's`() {
        start(PHONE)
        turnTo("Signal")
        resize(TURNED_TABLET)
        screen.mainClock.advanceTimeBy(1_000)
        screen.onNodeWithText("Cinema").assertIsSelected()
        screen.onNodeWithText(ON_TILE).assertIsDisplayed()
        assertEquals(PageId.Signal, SettingsStore(folder.root).home.page)
    }

    @Test
    fun `every column is found again where it was left`() {
        start(TURNED_TABLET)
        turnTo("Sound")
        screen.onNodeWithText(LAST_OF_SIGNAL).performScrollTo()
        turnTo("Start")
        screen.onNodeWithText(LAST_OF_SIGNAL).performScrollTo()
        screen.onNodeWithText(ON_TILE).assertIsDisplayed()
        resize(TABLET)
        screen.onNodeWithText(LAST_OF_SIGNAL).assertIsDisplayed()
        turnTo("Sound")
        screen.onNodeWithText("Mode").assertIsSelected()
        screen.onNodeWithText(LAST_OF_SIGNAL).assertIsDisplayed()
    }

    @Test
    fun `the sheet of the remote control closes once the remote control has its column`() {
        start(FOLDABLE)
        remoteButton.performClick()
        screen.waitForIdle()
        assertEquals(HomeSheet.Remote, home.state.value.sheet)
        resize(PHONE)
        assertEquals("nothing takes its place", HomeSheet.Remote, home.state.value.sheet)
        resize(TURNED_TABLET)
        assertEquals(null, home.state.value.sheet)
        screen.onNodeWithText(KEY).assertIsDisplayed()
    }

    @Test
    fun `tiles are arranged in one column with all of them, and nothing moves by itself`() {
        start(TURNED_TABLET)
        val before = home.state.value.page.tiles
        hold(ON_TILE)
        assertTrue(home.state.value.isArranging)
        screen.onNodeWithText(IN_SIGNAL).assertDoesNotExist()
        screen.onNodeWithContentDescription("Remove Remote").assertExists()
        screen.onRoot().performTouchInput { up() }
        screen.waitForIdle()
        assertEquals(before, home.state.value.page.tiles)
        goBack()
        screen.onNodeWithText(IN_SIGNAL).assertIsDisplayed()
    }

    /** Without the slightest move. */
    private fun hold(tile: String) {
        screen.onNodeWithText(tile).performTouchInput { down(center) }
        screen.mainClock.advanceTimeBy(1_000)
        screen.waitForIdle()
    }

    @Test
    fun `a tile held for a moment beside the remote control keeps its place among all tiles`() {
        start(TURNED_TABLET)
        val before = home.state.value.page.tiles
        hold(ON_TILE)
        screen.onRoot().performTouchInput { up() }
        screen.waitForIdle()
        assertTrue(home.state.value.isArranging)
        assertEquals(before, home.state.value.page.tiles)
    }

    @Test
    fun `a tile held beside the remote control moves on with the finger`() {
        start(TURNED_TABLET)
        hold("Movie")
        screen.onRoot().performTouchInput {
            repeat(10) { moveBy(Offset(0f, -height / 40f)) }
            up()
        }
        screen.waitForIdle()
        val kinds = home.state.value.page.tiles.map { it.kind }
        assertTrue("$kinds", kinds.indexOf(TileKind.SoundMode) < kinds.indexOf(TileKind.Remote))
    }

    @Test
    fun `starting to arrange does not scroll to the tile that comes back`() {
        start(DpSize(1280.dp, 600.dp))
        screen.runOnIdle { home.startArranging() }
        screen.waitForIdle()
        screen.onNodeWithContentDescription("Remove Sound").assertIsDisplayed()
    }

    private fun assertAllLegible(size: DpSize) {
        start(size, fontScale = 2f)
        for (page in listOf("Start", "Klang")) {
            turnTo(page)
            val problems = screen.onRoot(useUnmergedTree = true).fetchSemanticsNode().textProblems()
                // What scrolls may lie below what stands still.
                .filterNot { "lies over" in it || "leaves its tile" in it }
            assertEquals(problems.joinToString("\n"), 0, problems.size)
        }
    }

    @Test
    @Config(qualifiers = "+de")
    fun `in the largest type nothing is cut off in the narrowest columns`() = assertAllLegible(DpSize(700.dp, 1000.dp))

    @Test
    @Config(qualifiers = "+de")
    fun `nor in the narrowest three`() = assertAllLegible(DpSize(1120.dp, 800.dp))

    @Test
    fun `in the largest type the headings stay on one line`() {
        start(TURNED_TABLET, fontScale = 2f)
        assertLevel(heading(LIVING_ROOM).place, heading("Signal").place)
        assertLevel(heading(LIVING_ROOM).place, heading("Remote").place)
        turnTo("Sound")
        assertLevel(heading("Sound").place, heading("Signal").place)
    }

    @Test
    fun `the remote control grows no higher than its column`() {
        start(DpSize(1280.dp, 600.dp))
        val last = place("Back")
        assertTrue("$last above $volume", last.bottom <= volume.top)
    }

    @Test
    fun `in the lowest window every key can still be reached`() {
        start(DpSize(1280.dp, 480.dp))
        for (key in listOf(KEY, "Back")) screen.onNodeWithText(key).performScrollTo().performClick()
        assertEquals(listOf("key INFO", "key BACK"), link.calls)
        assertTrue(place(KEY).height >= 1.dp)
    }
}
