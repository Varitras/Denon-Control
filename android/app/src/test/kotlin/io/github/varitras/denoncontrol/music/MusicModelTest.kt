package io.github.varitras.denoncontrol.music

import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.PlayHow
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.receiver.RADIO
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.album
import io.github.varitras.denoncontrol.receiver.favourite
import io.github.varitras.denoncontrol.receiver.folder
import io.github.varitras.denoncontrol.receiver.pageOf
import io.github.varitras.denoncontrol.receiver.receiverView
import io.github.varitras.denoncontrol.receiver.service
import io.github.varitras.denoncontrol.receiver.station
import io.github.varitras.denoncontrol.receiver.track
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class MusicModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val link = FakeReceiverLink("Living room")
    private val music get() = link.music
    private val online = AppState(
        VolumeState(minimum = -80f),
        ConnectionState.Connected,
        view = receiverView(connection = Connection.Online)
    )
    private val connection = MutableStateFlow(online)
    private val told = mutableListOf<Notice>()
    private val saved = SavedStateHandle()
    private lateinit var model: MusicModel

    private val state get() = model.state.value
    private val level get() = checkNotNull(state.level)
    private val names get() = level.items.map(MusicItem::name)

    @Before
    fun start() {
        Dispatchers.setMain(dispatcher)
        model = newModel()
        settle()
        music.sections[MusicSection.FAVOURITES] = pageOf(listOf(favourite("North", 1), favourite("South", 2)))
        music.services = listOf(service("Radio", RADIO))
        music.pages["Radio 0"] = pageOf(listOf(folder("Jazz"), album("Open Water"), station("News")))
        music.pages["Radio/Jazz 0"] = pageOf(listOf(track("One"), track("Two")), next = 2, total = 4)
        music.pages["Radio/Jazz 2"] = pageOf(listOf(track("Three"), track("Four")), total = 4)
    }

    @After
    fun end() = Dispatchers.resetMain()

    private fun newModel() = MusicModel(link, connection, Pictures { null }, told::add, saved)

    private fun settle() = dispatcher.scheduler.runCurrent()

    private fun act(what: MusicModel.() -> Unit) {
        model.what()
        settle()
    }

    private fun tell(app: AppState) {
        connection.value = app
        settle()
    }

    private fun enter(name: String) = act { open(level.items.first { it.name == name }) }

    private fun openRadio() {
        act { open() }
        act { show(MusicTab.Services) }
        enter("Radio")
    }

    private fun newCalls(): List<String> = link.calls.toList().also { link.calls.clear() }

    @Test
    fun `it opens with the favourites and reads each tab when it is shown`() {
        assertNull(state.level)
        act { open() }
        assertEquals(listOf("North", "South"), names)
        act { show(MusicTab.Recent) }
        assertTrue(level.isEmpty)
        act { showRecent(MusicSection.RECENT_TRACKS) }
        act { show(MusicTab.Favourites) }
        val lists = listOf("FAVOURITES", "RECENT_STATIONS", "RECENT_TRACKS", "FAVOURITES").map { "list $it" }
        assertEquals(lists, newCalls())
    }

    @Test
    fun `the tab open last comes back, also after the process ended`() {
        act { open() }
        act { show(MusicTab.Recent) }
        act { showRecent(MusicSection.RECENT_TRACKS) }
        act { close() }
        assertFalse(state.isOpen)
        model = newModel()
        settle()
        act { open() }
        assertEquals(MusicPlace.Account(MusicSection.RECENT_TRACKS), level.place)
    }

    @Test
    fun `back leads up step by step, and the lists above are still there`() {
        openRadio()
        enter("Jazz")
        act { readOn() }
        assertEquals(listOf("One", "Two", "Three", "Four"), names)
        assertEquals(listOf("Radio"), level.place.above)
        newCalls()
        act { assertTrue(back()) }
        assertEquals(listOf("Jazz", "Open Water", "News"), names)
        act { assertTrue(back()) }
        assertEquals(listOf("Radio"), names)
        act { assertFalse(back()) }
        assertEquals(emptyList<String>(), newCalls())
    }

    @Test
    fun `the late answer of a list that was left changes nothing`() {
        openRadio()
        val waiting = mutableListOf<CompletableDeferred<Unit>>()
        music.waiting = waiting
        enter("Jazz")
        assertTrue(level.isReading)
        act { back() }
        val before = state
        waiting.forEach { it.complete(Unit) }
        settle()
        assertEquals(before, state)
        enter("Jazz")
        assertEquals("the new list waits for an answer of its own", emptyList<String>(), names)
    }

    @Test
    fun `a page is asked for once, however often its end comes into view`() {
        openRadio()
        enter("Jazz")
        newCalls()
        repeat(3) { model.readOn() }
        settle()
        act { readOn() }
        assertEquals(listOf("browse Radio/Jazz 2"), newCalls())
        assertEquals(4, names.size)
    }

    @Test
    fun `a page without entries is not the end while more follows`() {
        openRadio()
        music.pages["Radio/Jazz 0"] = pageOf(emptyList(), next = 100, total = 150)
        music.pages["Radio/Jazz 100"] = pageOf(emptyList(), next = 200, total = 50)
        music.pages["Radio/Jazz 200"] = pageOf(listOf(track("Late")), total = 1)
        enter("Jazz")
        assertEquals(listOf("Late"), names)
        assertFalse(level.isEmpty)
    }

    @Test
    fun `after a failed page only trying again reads on, from the same place`() {
        openRadio()
        enter("Jazz")
        music.problems += MusicException.NoAnswer()
        act { readOn() }
        assertTrue(level.failure?.problem is MusicException.NoAnswer)
        assertEquals(listOf("One", "Two"), names)
        newCalls()
        act { readOn() }
        assertEquals(emptyList<String>(), newCalls())
        act { retry() }
        assertEquals(listOf("browse Radio/Jazz 2"), newCalls())
        assertEquals(4, names.size)
        assertNull(level.failure)
    }

    @Test
    fun `reading again keeps the list until the answer and goes back to its first page`() {
        openRadio()
        enter("Jazz")
        act { readOn() }
        music.problems += MusicException.NoAnswer()
        act { refresh() }
        assertEquals(4, names.size)
        act { retry() }
        assertEquals(listOf("One", "Two"), names)
        assertEquals(2u, level.next)
    }

    @Test
    fun `a search is a list of its own over the service it is for`() {
        val kind = MusicSearchKind(4, "Station")
        music.searchKinds[RADIO] = listOf(kind)
        music.pages["$RADIO/4/water 0"] = pageOf(listOf(folder("Water Radio")))
        openRadio()
        enter("Jazz")
        assertEquals("the folder has the search of its service", listOf(kind), level.searchKinds)
        act { search(kind, "  ") }
        assertEquals(listOf("One", "Two"), names)
        act { search(kind, " water ") }
        assertEquals(MusicPlace.Hits(listOf(music.services[0].opens), kind, "water"), level.place)
        assertEquals(listOf("Radio"), level.place.above)
        enter("Water Radio")
        assertEquals("browse Radio/Water Radio 0", newCalls().last())
        act { back() }
        act { back() }
        assertEquals(listOf("One", "Two"), names)
    }

    @Test
    fun `the search arrives also when scrolling reads on meanwhile`() {
        music.pages["Radio 0"] = pageOf(listOf(folder("Jazz")), next = 1, total = 2)
        music.searchKinds[RADIO] = listOf(MusicSearchKind(4, "Station"))
        openRadio()
        act { readOn() }
        assertEquals(1, level.searchKinds.size)
    }

    @Test
    fun `the second of two quick taps opens nothing in the next list`() {
        openRadio()
        val jazz = level.items[0]
        act {
            open(jazz)
            open(jazz)
        }
        assertEquals(3, state.levels.size)
        assertEquals("browse Radio/Jazz 0", newCalls().last { "browse" in it })
    }

    @Test
    fun `one task at a time, while lists still open`() {
        openRadio()
        val news = level.items[2]
        val end = CompletableDeferred<Unit>()
        music.taskEnds = end
        newCalls()
        act { play(news) }
        act { play(news) }
        act { saveStation() }
        assertEquals(MusicTask.Play(news, PlayHow.NOW), state.task)
        enter("Jazz")
        end.complete(Unit)
        settle()
        assertEquals(listOf("play News NOW", "browse Radio/Jazz 0"), newCalls())
        assertNull(state.task)
        assertEquals(listOf<Notice>(Notice.MusicStarted("News", PlayHow.NOW)), told)
    }

    @Test
    fun `another source is asked about before HEOS takes its place`() {
        act { open() }
        val north = level.items[0]
        music.taskProblem = MusicException.OtherSource()
        act { play(north) }
        assertEquals(MusicQuestion.ChooseSource(MusicTask.Play(north, PlayHow.NOW)), state.question)
        act { answer(isYes = false) }
        assertNull(state.question)
        music.taskProblem = MusicException.OtherSource()
        act { play(north) }
        newCalls()
        act { answer(isYes = true) }
        assertEquals(listOf("play North NOW on HEOS"), newCalls())
        assertEquals(1, told.size)
    }

    @Test
    fun `a question comes too late for a page that was closed`() {
        act { open() }
        val end = CompletableDeferred<Unit>()
        music.taskEnds = end
        music.taskProblem = MusicException.OtherSource()
        act { play(level.items[0]) }
        act { close() }
        newCalls()
        end.complete(Unit)
        settle()
        assertNull(state.question)
        act { saveStation() }
        tell(online.copy(connection = ConnectionState.Connecting))
        tell(online)
        assertEquals("nothing is read for it either", listOf("save station"), newCalls())
        assertNull(state.task)
    }

    @Test
    fun `favourites are read again once they changed`() {
        act { open() }
        val north = level.items[0]
        newCalls()
        act { askToRemove(north) }
        assertEquals(MusicQuestion.Remove(north), state.question)
        act { answer(isYes = true) }
        assertEquals(listOf("remove favourite North", "list FAVOURITES"), newCalls())
        act { saveStation() }
        assertEquals(listOf("save station", "list FAVOURITES"), newCalls())
        assertEquals(listOf<Notice>(Notice.StationSaved), told)
        music.taskProblem = MusicException.Changed()
        act { play(north) }
        assertEquals(listOf("play North NOW", "list FAVOURITES"), newCalls())
        assertTrue((told.last() as Notice.Music).problem is MusicException.Changed)
        act { show(MusicTab.Playlists) }
        newCalls()
        act { saveStation() }
        assertEquals("another list stays as it is", listOf("save station"), newCalls())
    }

    @Test
    fun `a list that never came is read once the receiver is back, and one that did stays`() {
        tell(online.copy(connection = ConnectionState.Connecting))
        act { open() }
        assertEquals("nothing is asked without a connection", emptyList<String>(), newCalls())
        assertFalse(level.isEmpty || level.isReading)
        tell(online)
        assertEquals(listOf("North", "South"), names)
        newCalls()
        tell(online.copy(connection = ConnectionState.Connecting))
        assertEquals(listOf("North", "South"), names)
        tell(online)
        assertEquals(emptyList<String>(), newCalls())
    }

    @Test
    fun `a read cut off by a lost connection begins anew`() {
        val waiting = mutableListOf<CompletableDeferred<Unit>>()
        music.waiting = waiting
        act { open() }
        tell(online.copy(connection = ConnectionState.Connecting))
        assertFalse(level.isReading)
        music.waiting = null
        tell(online)
        waiting.single().completeExceptionally(MusicException.NotConnected())
        settle()
        assertEquals(listOf("North", "South"), names)
        assertNull(level.failure)
        assertEquals(listOf("list FAVOURITES", "list FAVOURITES"), newCalls())
    }

    @Test
    fun `a receiver that is off is not asked until it is on`() {
        tell(online.copy(view = receiverView(power = false)))
        act { open() }
        assertFalse(state.isReachable)
        assertEquals(emptyList<String>(), newCalls())
        tell(online)
        assertEquals(listOf("North", "South"), names)
    }

    @Test
    fun `a list that failed below is read again on the way back only if it never came`() {
        act { open() }
        act { show(MusicTab.Services) }
        music.problems += MusicException.ServiceSignedOut()
        enter("Radio")
        assertTrue(level.failure?.problem is MusicException.ServiceSignedOut)
        assertFalse(level.isEmpty)
        newCalls()
        act { back() }
        assertEquals(emptyList<String>(), newCalls())
    }

    @Test
    fun `the lists of the account say how much they leave out`() {
        music.sections[MusicSection.PLAYLISTS] = pageOf(listOf(track("One")), total = 130)
        act { open() }
        act { show(MusicTab.Playlists) }
        assertEquals(129, level.missing)
        openRadio()
        enter("Jazz")
        assertEquals(0, level.missing)
    }
}
