package io.github.varitras.denoncontrol.ui.home

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.ReceiverConnection
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.Template
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.tiles.TileSize
import io.github.varitras.denoncontrol.ui.AppScreen
import io.github.varitras.denoncontrol.ui.LIVING_ROOM
import io.github.varitras.denoncontrol.ui.parts.shown
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class HomeScreenTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private val page get() = home.state.value.page
    private val kinds get() = page.tiles.map { it.kind }

    private fun showFilm(): ReceiverConnection = show(link).also {
        screen.runOnIdle { link.goOnline(Scenes.film) }
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun arrange() {
        showFilm()
        screen.runOnIdle { home.startArranging() }
        screen.waitForIdle()
    }

    /** A tile while the page is arranged. */
    private fun tile(name: String) = screen.onNode(
        hasContentDescription(name) and SemanticsMatcher.keyIsDefined(SemanticsActions.CustomActions)
    )

    private fun act(tile: String, action: String) {
        val actions = tile(tile).fetchSemanticsNode().config[SemanticsActions.CustomActions]
        screen.runOnIdle { actions.single { it.label == action }.action() }
        screen.waitForIdle()
    }

    private fun TouchInjectionScope.hold() {
        down(center)
        // Past any long press, but the clock of the test stands otherwise.
        advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
        move()
    }

    @Test
    fun `the pages are switched above and by swiping`() {
        showFilm()
        screen.onNodeWithText("Cinema").assertIsSelected()
        tap("Signal")
        assertEquals(PageId.Signal, page.id)
        screen.onNodeWithText("Colorimetry").assertIsDisplayed()
        screen.onNodeWithText("History").performScrollTo().assertIsDisplayed()
        tap("Cinema")
        screen.onRoot().performTouchInput { swipeLeft(startX = width * 0.8f, endX = width * 0.2f) }
        screen.waitForIdle()
        assertEquals(PageId.Music, page.id)
        screen.onNodeWithText("Music").assertIsSelected()
        screen.onRoot().performTouchInput { swipeLeft(startX = width * 0.8f, endX = width * 0.2f) }
        screen.waitForIdle()
        assertEquals(PageId.Signal, page.id)
    }

    @Test
    fun `holding the signal page arranges nothing`() {
        showFilm()
        tap("Signal")
        screen.onNodeWithText("Colorimetry").performTouchInput {
            hold()
            up()
        }
        screen.waitForIdle()
        assertFalse(home.state.value.isArranging)
    }

    @Test
    fun `sources, sound and quick selects are chosen on their tiles`() {
        showFilm()
        tap("Game")
        tap("Quick select 2")
        screen.runOnIdle { home.load(Template.CoverAndData) }
        tap("Pure")
        assertEquals(listOf("source GAME1", "quick select 2", "category PURE"), link.calls)
    }

    @Test
    fun `lists open for what has no room on a tile`() {
        showFilm()
        tap("All")
        tap("HEOS")
        tap("Room correction")
        tap("Dirac 2: Whole room")
        screen.runOnIdle { home.load(Template.CoverAndData) }
        screen.waitForIdle()
        val movie = screen.onNodeWithText("Movie")
        assertEquals("All sound modes", movie.fetchSemanticsNode().config[SemanticsActions.OnClick].label)
        movie.performScrollTo().performClick()
        screen.waitForIdle()
        tap("Stereo")
        assertEquals(listOf("source NET", "dirac 2", "mode MUSIC Stereo"), link.calls)
    }

    @Test
    fun `zone 2 and the timer are set in their sheets`() {
        showFilm()
        screen.runOnIdle {
            home.add(TileKind.Zone2)
            home.add(TileKind.Sleep)
        }
        screen.waitForIdle()
        screen.onNodeWithText("Zone 2").performScrollTo().performClick()
        screen.waitForIdle()
        screen.onNodeWithContentDescription("Louder").performClick()
        tap("On")
        tap("Source")
        tap("Phono")
        screen.onNodeWithText("Sleep timer").performScrollTo().performClick()
        screen.waitForIdle()
        tap("60 min")
        val zone2 = listOf("step up in zone 2", "power false in zone 2", "source PHONO in zone 2")
        assertEquals(zone2 + "sleep 60", link.calls)
    }

    @Test
    fun `before everything was read only the source can be chosen`() {
        show(link)
        screen.runOnIdle { link.report(Scenes.film.copy(connection = Connection.Reading)) }
        screen.waitForIdle()
        link.calls.clear()
        screen.onNodeWithText("Quick select 2").assertIsNotEnabled()
        tap("Game")
        assertEquals(listOf("source GAME1"), link.calls)
    }

    @Test
    fun `holding a tile starts the arranging, and the same finger moves it on`() {
        showFilm()
        screen.onNodeWithText("Dolby Atmos").performTouchInput { hold() }
        screen.waitForIdle()
        assertTrue(home.state.value.isArranging)
        screen.onNodeWithText("Arrange Cinema").assertIsDisplayed()
        screen.onNodeWithContentDescription("Volume").assertDoesNotExist()
        assertEquals(Template.Cinema.tiles, page.tiles)
        screen.onRoot().performTouchInput {
            repeat(10) { moveBy(Offset(width / 20f, 0f)) }
            up()
        }
        screen.waitForIdle()
        assertEquals(listOf(TileKind.Picture, TileKind.Sound, TileKind.Remote), kinds.take(3))
        assertEquals(emptyList<String>(), link.calls)
        tap("Done")
        assertEquals(page, SettingsStore(folder.root).home.pages[PageId.Cinema])
    }

    @Test
    fun `a tile let go where it was is not moved, and a tap on it does nothing`() {
        arrange()
        tile("Sources").performTouchInput {
            hold()
            up()
        }
        tile("Quick select").performTouchInput {
            down(Offset(width / 8f, height / 2f))
            up()
        }
        screen.waitForIdle()
        assertEquals(Template.Cinema.tiles, page.tiles)
        assertFalse(home.state.value.pages.canUndo)
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `letting go of a button after holding it is no tap`() {
        showFilm()
        screen.onNodeWithText("Game").performTouchInput {
            hold()
            up()
        }
        screen.waitForIdle()
        assertTrue(home.state.value.isArranging)
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `holding a key of the remote control presses it and leaves the tiles alone`() {
        showFilm()
        val down = screen.onNodeWithContentDescription("Down")
        down.performTouchInput { down(center) }
        screen.mainClock.advanceTimeBy(1_000)
        assertFalse(home.state.value.isArranging)
        assertEquals(listOf("key DOWN", "key DOWN", "key DOWN"), link.calls)
        screen.runOnIdle { home.turnTo(PageId.Signal) }
        screen.waitForIdle()
        screen.mainClock.advanceTimeBy(1_000)
        val pressed = link.calls.size
        screen.mainClock.advanceTimeBy(2_000)
        assertEquals("the key is gone with its page", pressed, link.calls.size)
    }

    @Test
    fun `beside its keys the remote control is picked up like any tile`() {
        showFilm()
        val right = screen.onNodeWithContentDescription("Right").getBoundsInRoot()
        val up = screen.onNodeWithContentDescription("Up").getBoundsInRoot()
        screen.onRoot().performTouchInput {
            down(Offset(right.left.toPx() + 10f, up.top.toPx() + 10f))
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
            move()
            up()
        }
        screen.waitForIdle()
        assertTrue(home.state.value.isArranging)
        assertEquals(emptyList<String>(), link.calls)
    }

    /** The middle of everything that can be tapped on the page, apart from the keys that repeat. */
    private fun buttons(): List<Offset> {
        val directions = setOf("Up", "Down", "Left", "Right")
        val onTile = hasClickAction() and isEnabled() and
            hasAnyAncestor(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
        return screen.onAllNodes(onTile, useUnmergedTree = true).fetchSemanticsNodes()
            .filterNot { it.words().any(directions::contains) || it.descriptions().any(directions::contains) }
            .map { it.boundsInRoot.center }
    }

    private fun SemanticsNode.descriptions(): List<String> =
        config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() + children.flatMap { it.descriptions() }

    @Test
    fun `holding any tile starts the arranging, whatever button is under the finger`() {
        showFilm()
        val problems = mutableListOf<String>()
        for (tile in TileKind.entries.flatMap { kind -> kind.sizes.map { Tile(kind, it) } }) {
            screen.runOnIdle {
                kinds.forEach(home::remove)
                home.add(tile.kind)
                repeat(tile.kind.sizes.indexOf(tile.size)) { home.resize(tile.kind) }
            }
            screen.waitForIdle()
            val places = buttons()
            assertTrue("$tile has nothing to tap", places.isNotEmpty())
            for (place in places) {
                link.calls.clear()
                screen.onRoot().performTouchInput {
                    down(place)
                    advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
                    move()
                }
                screen.mainClock.advanceTimeBy(1_000)
                // A sheet that opened by mistake is a second one.
                screen.onAllNodes(isRoot()).onFirst().performTouchInput { up() }
                screen.waitForIdle()
                val state = home.state.value
                if (!state.isArranging || state.sheet != null) problems += "$tile $place: no arranging, ${state.sheet}"
                if (link.calls.isNotEmpty()) problems += "$tile $place: ${link.calls}"
                screen.runOnIdle {
                    home.closeSheet()
                    home.endArranging()
                }
                screen.waitForIdle()
            }
        }
        assertEquals(problems.joinToString("\n"), 0, problems.size)
    }

    @Test
    fun `hiding the last page of tiles leads to the first`() {
        showFilm()
        tap("Music")
        screen.runOnIdle {
            home.startArranging()
            home.hidePage()
        }
        screen.onNodeWithText("Arrange Cinema").assertIsDisplayed()
        screen.onNodeWithContentDescription("More for this page").performClick()
        screen.onNodeWithText("Rename page").assertIsDisplayed()
        screen.onNodeWithText("Hide page").assertDoesNotExist()
        tap("Show “Music”")
        tap("Done")
        screen.onNodeWithText("Music").assertIsSelected()
    }

    @Test
    fun `tiles are removed, resized, added and brought back`() {
        arrange()
        screen.onNodeWithContentDescription("Undo").assertIsNotEnabled()
        screen.onNodeWithContentDescription("Remove Picture").performClick()
        screen.onNodeWithContentDescription("Change the size of Sound").performClick()
        screen.waitForIdle()
        assertEquals(Tile(TileKind.Sound, TileSize(2, 1)), page.tiles.first())
        assertFalse(TileKind.Picture in kinds)
        tap("Picture")
        assertEquals(TileKind.Picture, kinds.last())
        screen.onNode(hasText("Data sheet")).performScrollTo().performClick()
        assertEquals(Template.DataSheet.tiles, page.tiles)
        repeat(4) { screen.onNodeWithContentDescription("Undo").performClick() }
        screen.waitForIdle()
        assertEquals(Template.Cinema.tiles, page.tiles)
    }

    @Test
    fun `a screen reader has the same steps as actions`() {
        arrange()
        val first = tile("Sound").fetchSemanticsNode().config
        assertEquals("2 by 2", first.getOrNull(SemanticsProperties.StateDescription))
        val labels = first[SemanticsActions.CustomActions].map { it.label }
        assertEquals(listOf("Move back", "Change size", "Remove"), labels)
        act("Sound", "Move back")
        act("Picture", "Change size")
        act("Remote", "Move forward")
        act("Room correction", "Remove")
        assertEquals(listOf(TileKind.Picture, TileKind.Remote, TileKind.Sound, TileKind.SoundMode), kinds.take(4))
        assertEquals(TileSize(2, 1), page.tiles.first().size)
    }

    @Test
    fun `a page is renamed, hidden and shown again`() {
        arrange()
        screen.onNodeWithContentDescription("More for this page").performClick()
        tap("Hide page")
        screen.onNodeWithText("Arrange Music").assertIsDisplayed()
        screen.onNodeWithContentDescription("More for this page").performClick()
        tap("Show “Cinema”")
        screen.onNodeWithText("Arrange Cinema").assertIsDisplayed()
        // A text field in a dialog never comes to rest in these tests, so the name comes from here.
        screen.runOnIdle { home.rename("Films") }
        screen.onNodeWithText("Arrange Films").assertIsDisplayed()
    }

    @Test
    fun `an empty page says how to fill it`() {
        showFilm()
        screen.runOnIdle { kinds.forEach(home::remove) }
        screen.waitForIdle()
        screen.onNodeWithText("This page is empty.").assertIsDisplayed()
        tap("Arrange the start page")
        assertTrue(home.state.value.isArranging)
    }
}
