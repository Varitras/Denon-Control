package io.github.varitras.denoncontrol.ui.music

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.RADIO
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.album
import io.github.varitras.denoncontrol.receiver.favourite
import io.github.varitras.denoncontrol.receiver.folder
import io.github.varitras.denoncontrol.receiver.pageOf
import io.github.varitras.denoncontrol.receiver.service
import io.github.varitras.denoncontrol.receiver.station
import io.github.varitras.denoncontrol.receiver.track
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.AppScreen
import io.github.varitras.denoncontrol.ui.LIVING_ROOM
import io.github.varitras.denoncontrol.ui.MusicOfOneReceiver
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class MusicPageTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM, "Bedroom")

    @Before
    fun fill() {
        val favourites = listOf(favourite("Radio North", 1, genre = "Jazz"), favourite("Radio South", 2))
        link.music.sections[MusicSection.FAVOURITES] = pageOf(favourites)
        link.music.services = listOf(service("Radio", RADIO))
        val jazz = listOf(folder("Jazz"), album("Open Water"), station("News"))
        link.music.pages["Radio 0"] = pageOf(jazz)
        link.music.pages["Radio/Jazz 0"] = pageOf((1..100).map { track("Title $it") }, next = 100, total = 120)
        link.music.pages["Radio/Jazz 100"] = pageOf((101..120).map { track("Title $it") }, total = 120)
    }

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    /** From the page "More", which is there whatever plays. */
    private fun openMusic(view: ReceiverView = Scenes.film) {
        show(link)
        tell(view)
        screen.onNode(hasText("More") and isSelectable()).performClick()
        tap("Music")
        link.calls.clear()
    }

    private fun openRadio() {
        openMusic()
        tap("Services")
        tap("Radio")
        link.calls.clear()
    }

    private fun title(text: String) = screen.onNode(hasText(text) and isHeading())

    private fun describedAs(name: String) = screen.onNodeWithContentDescription(name)

    private fun press(name: String) {
        describedAs(name).performClick()
        screen.waitForIdle()
    }

    private fun scrollTo(text: String) {
        screen.onNode(hasScrollAction()).performScrollToNode(hasText(text))
        screen.waitForIdle()
    }

    private fun newCalls(): List<String> = link.calls.toList().also { link.calls.clear() }

    @Test
    fun `a tap plays a station, says so and leaves the page open`() {
        openMusic()
        screen.onNodeWithText("Jazz").assertIsDisplayed()
        tap("Radio North")
        assertEquals(listOf("play Radio North NOW"), newCalls())
        screen.onNodeWithText("Playing: Radio North").assertIsDisplayed()
        title("Music").assertIsDisplayed()
    }

    @Test
    fun `back goes up to where the list was left, then out`() {
        openRadio()
        tap("Jazz")
        title("Jazz").assertIsDisplayed()
        scrollTo("Title 90")
        scrollTo("Title 115")
        assertEquals(listOf("browse Radio/Jazz 0", "browse Radio/Jazz 100"), newCalls())
        link.music.pages["Radio/Jazz 0"] = pageOf(listOf(folder("Late")) + (1..60).map { track("Title $it") })
        press("Back")
        tap("Jazz")
        scrollTo("Title 50")
        scrollTo("Late")
        tap("Late")
        title("Late").assertIsDisplayed()
        screen.onNodeWithText("Radio › Jazz").assertIsDisplayed()
        screen.onNodeWithText("No entries").assertIsDisplayed()
        goBack()
        screen.onNodeWithText("Late").assertIsDisplayed()
        goBack()
        title("Radio").assertIsDisplayed()
        goBack()
        title("Music").assertIsDisplayed()
        screen.onNode(hasText("Services") and isSelectable()).assertIsSelected()
        goBack()
        title("More").assertIsDisplayed()
    }

    @Test
    fun `a list comes back scrolled as it was`() {
        link.music.pages["Radio/Jazz 0"] = pageOf((1..60).map { folder("Folder $it") })
        openRadio()
        tap("Jazz")
        scrollTo("Folder 40")
        tap("Folder 40")
        goBack()
        screen.onNodeWithText("Folder 40").assertIsDisplayed()
        goBack()
        tap("Jazz")
        screen.onNodeWithText("Folder 1").assertIsDisplayed()
    }

    @Test
    fun `the music opens from the player and stays when its title goes`() {
        show(link)
        tell(Scenes.music)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tap("Paper Boats")
        press("Music")
        screen.onNodeWithText("Radio North").assertIsDisplayed()
        goBack()
        describedAs("Close the player").assertIsDisplayed()
        press("Music")
        tell(Scenes.film)
        screen.onNodeWithText("Radio North").assertIsDisplayed()
        goBack()
        describedAs("Close the player").assertDoesNotExist()
    }

    @Test
    fun `the tile of an idle HEOS leads to the music`() {
        show(link)
        tell(Scenes.waitingForMusic)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tap("Choose music")
        screen.onNodeWithText("Radio North").assertIsDisplayed()
    }

    @Test
    fun `another source is only changed after a question`() {
        openMusic()
        link.music.taskProblem = MusicException.OtherSource()
        tap("Radio South")
        screen.onNodeWithText("Choose HEOS as the source?").assertIsDisplayed()
        newCalls()
        tap("Cancel")
        assertEquals(emptyList<String>(), newCalls())
        link.music.taskProblem = MusicException.OtherSource()
        tap("Radio South")
        newCalls()
        tap("Choose")
        assertEquals(listOf("play Radio South NOW on HEOS"), newCalls())
    }

    @Test
    fun `an album opens on a tap and is queued from its menu`() {
        openRadio()
        val ways = listOf("Play now", "Play next", "Add to the end", "Replace the queue")
        for (way in ways) {
            press("More about Open Water")
            tap(way)
        }
        assertEquals(listOf("NOW", "NEXT", "AT_END", "REPLACE_QUEUE").map { "play Open Water $it" }, newCalls())
        describedAs("More about News").assertDoesNotExist()
        tap("Open Water")
        title("Open Water").assertIsDisplayed()
    }

    @Test
    fun `a favourite goes after a question`() {
        openMusic()
        press("More about Radio North")
        screen.onNodeWithText("Play now").assertDoesNotExist()
        tap("Remove")
        screen.onNodeWithText("Remove from the favourites?").assertIsDisplayed()
        tap("Remove")
        assertEquals(listOf("remove favourite Radio North", "list FAVOURITES"), newCalls())
    }

    @Test
    fun `the search waits for its key, and its text is there on the way back`() {
        link.music.searchKinds[RADIO] = listOf(MusicSearchKind(4, "Station"), MusicSearchKind(2, "Album"))
        openRadio()
        screen.onNode(hasSetTextAction()).performTextInput("water")
        tap("Album")
        assertEquals(emptyList<String>(), newCalls())
        screen.onNode(hasSetTextAction()).performImeAction()
        screen.waitForIdle()
        assertEquals(listOf("search $RADIO/2/water 0"), newCalls())
        title("“water”").assertIsDisplayed()
        screen.onNodeWithText("No hits").assertIsDisplayed()
        goBack()
        screen.onNode(hasSetTextAction() and hasText("water")).assertIsDisplayed()
        press("Clear the text")
        screen.onNode(hasSetTextAction()).performImeAction()
        assertEquals(emptyList<String>(), newCalls())
    }

    @Test
    fun `a failure says why and can be tried again`() {
        openMusic()
        for ((problem, text) in listOf(
            MusicException.SignedOut() to "Sign in with the HEOS app",
            MusicException.NoAnswer() to "HEOS does not answer"
        )) {
            link.music.problems += problem
            tap("Playlists")
            screen.onNodeWithText(text).assertIsDisplayed()
            screen.onNodeWithText("No playlists yet").assertDoesNotExist()
        }
        tap("Try again")
        screen.onNodeWithText("No playlists yet").assertIsDisplayed()
    }

    @Test
    fun `pulling down reads the list again`() {
        openMusic()
        link.music.sections[MusicSection.FAVOURITES] = pageOf(listOf(favourite("Radio West", 1)))
        screen.onNode(hasScrollAction()).performTouchInput { swipeDown() }
        screen.waitForIdle()
        assertEquals(listOf("list FAVOURITES"), newCalls())
        screen.onNodeWithText("Radio West").assertIsDisplayed()
    }

    @Test
    fun `a receiver that is off can be switched on from here`() {
        openMusic(Scenes.film.run { copy(main = main.copy(power = false)) })
        screen.onNodeWithText("Receiver is off").assertIsDisplayed()
        screen.onNodeWithText("Radio North").assertDoesNotExist()
        tap("Switch on")
        assertEquals(listOf("power true"), newCalls())
        tell(Scenes.film)
        screen.onNodeWithText("Radio North").assertIsDisplayed()
    }

    @Test
    fun `without a connection the list stays and waits`() {
        openMusic()
        tell(Scenes.film.copy(connection = Connection.Waiting(60_000u)))
        screen.onNodeWithText("Receiver not reachable").assertIsDisplayed()
        screen.onNode(hasText("Radio North")).assertIsNotEnabled()
        tell(Scenes.film)
        screen.onNode(hasText("Radio North")).assertIsEnabled()
        assertEquals(emptyList<String>(), newCalls().filter { "list" in it })
    }

    @Test
    fun `the star makes a playing station a favourite`() {
        show(link)
        tell(Scenes.station)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tap("The Evening Programme")
        link.calls.clear()
        val end = CompletableDeferred<Unit>()
        link.music.taskEnds = end
        val star = "Save the station as a favourite"
        press(star)
        describedAs(star).assertIsNotEnabled()
        screen.runOnIdle { end.complete(Unit) }
        screen.onNodeWithText("Saved").assertIsDisplayed()
        assertEquals(listOf("save station"), newCalls())
        tell(Scenes.music)
        describedAs(star).assertDoesNotExist()
    }

    @Test
    fun `only another receiver closes the music, not the name of the first one arriving`() {
        var receiver by mutableStateOf<String?>(null)
        var closed = 0
        screen.setContent { MusicOfOneReceiver(receiver) { closed++ } }
        fun closedWith(name: String?): Int {
            receiver = name
            screen.waitForIdle()
            return closed
        }
        assertEquals(0, closedWith(LIVING_ROOM))
        assertEquals(0, closedWith(null))
        assertEquals(0, closedWith(LIVING_ROOM))
        assertEquals(1, closedWith("Bedroom"))
    }

    @Test
    fun `the music of a removed receiver closes`() {
        openMusic()
        screen.runOnIdle { connection.remove(LIVING_ROOM) }
        screen.waitForIdle()
        title("More").assertIsDisplayed()
    }
}
