package io.github.varitras.denoncontrol.tiles

import android.graphics.Bitmap
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SourceKind
import io.github.varitras.denoncontrol.core.SourceView
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Notice
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.receiver.receiverView
import io.github.varitras.denoncontrol.receiver.song
import io.github.varitras.denoncontrol.receiver.source
import io.github.varitras.denoncontrol.settings.Brightness
import io.github.varitras.denoncontrol.settings.OpeningPage
import io.github.varitras.denoncontrol.settings.SettingsStore
import java.io.ByteArrayOutputStream
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val LIVING_ROOM = "Living room"
private const val COVER = "http://192.0.2.7/lake.png"

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class HomeModelTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val dispatcher = StandardTestDispatcher()
    private val connection = MutableStateFlow(app())
    private val notices = mutableListOf<Notice>()
    private val loaded = mutableListOf<String>()
    private var pictures = mapOf<String, ByteArray>()

    private val film = source("MPLAY")
    private val turntable = source("PHONO", SourceKind.TURNTABLE)

    @Before
    fun setMain() = Dispatchers.setMain(dispatcher)

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun app(source: SourceView? = null) = AppState(
        volume = VolumeState(minimum = -80f),
        connection = ConnectionState.Connected,
        receiver = LIVING_ROOM,
        view = receiverView(),
        told = receiverView().run { copy(main = main.copy(source = source)) }
    )

    private fun model(disk: CoroutineDispatcher = dispatcher, isNewStart: Boolean = true): HomeModel {
        val covers = Covers(dispatcher) { url ->
            loaded += url
            pictures[url]
        }
        return HomeModel(
            connection,
            SettingsStore(folder.root),
            covers,
            ::isSoundOnlyInTests,
            tell = { notices += it },
            afterwards = CoroutineScope(dispatcher),
            isNewStart = isNewStart,
            disk = disk,
            clock = { dispatcher.scheduler.currentTime }
        ).also { settle() }
    }

    private fun settle() = dispatcher.scheduler.runCurrent()

    private fun report(state: AppState) {
        connection.value = state
        settle()
    }

    private fun picture(colour: Int) = ByteArrayOutputStream().also { stream ->
        Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).apply { eraseColor(colour) }
            .compress(Bitmap.CompressFormat.PNG, 100, stream)
    }.toByteArray()

    private val HomeModel.page get() = state.value.page

    @Test
    fun `the page follows the source and is found again after a restart`() {
        val model = model()
        report(app(film))
        assertEquals(PageId.Cinema, model.page.id)
        report(app(turntable))
        assertEquals(PageId.Music, model.page.id)
        settle()
        assertEquals(PageId.Music, model().page.id)
    }

    private fun appLastAt(source: SourceView) = app().run {
        val last = checkNotNull(view)
        copy(connection = ConnectionState.Connecting, view = last.copy(main = last.main.copy(source = source)))
    }

    /** What a screen would be drawn with first, and all that came after it. */
    private fun pagesShown(model: HomeModel, act: () -> Unit): List<PageId> {
        val pages = mutableListOf<PageId>()
        val watching = CoroutineScope(Dispatchers.Unconfined).launch {
            model.state.collect { if (it.isOpened) pages += it.page.id }
        }
        act()
        watching.cancel()
        return pages.fold(emptyList()) { all, page -> if (page == all.lastOrNull()) all else all + page }
    }

    @Test
    fun `the first page shown suits the source known from last time`() {
        connection.value = app().copy(receiver = null, view = null, connection = ConnectionState.Starting)
        val model = model()
        assertFalse(model.state.value.isOpened)
        assertEquals(listOf(PageId.Music), pagesShown(model) { report(appLastAt(turntable)) })
    }

    @Test
    fun `another source than last time turns the page once, and never again`() {
        val model = model()
        model.setFollowsSource(false)
        connection.value = appLastAt(turntable)
        val opened = model()
        val pages = pagesShown(opened) {
            report(app(film))
            report(app(turntable))
        }
        assertEquals(listOf(PageId.Music, PageId.Cinema), pages)
    }

    @Test
    fun `a list opened and closed since the start keeps the page`() {
        connection.value = appLastAt(film)
        val model = model()
        model.openSheet(HomeSheet.Remote)
        model.closeSheet()
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `arranging since the start keeps the page`() {
        connection.value = appLastAt(film)
        val model = model()
        model.startArranging()
        model.endArranging()
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `another receiver since the start keeps the page`() {
        connection.value = appLastAt(film)
        val model = model()
        report(app().copy(receiver = "Den", view = null))
        report(app(turntable).copy(receiver = "Den"))
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `a screen that comes back has the page it had, a new start the one chosen`() {
        model().run {
            setOpening(OpeningPage.Cinema)
            turnTo(PageId.Signal)
        }
        settle()
        connection.value = appLastAt(turntable)
        assertEquals(PageId.Signal, model(isNewStart = false).page.id)
        assertEquals(PageId.Cinema, model().page.id)
    }

    @Test
    fun `switched off, the main zone's lists close and those of zone 2 stay`() {
        val model = model()
        val off = app(film).copy(view = receiverView(power = false))
        for (sheet in listOf(
            HomeSheet.Sources(ZoneId.MAIN),
            HomeSheet.SoundModes,
            HomeSheet.DiracSlots,
            HomeSheet.Sleep(ZoneId.MAIN)
        )) {
            report(app(film))
            model.openSheet(sheet)
            report(off)
            assertNull(model.state.value.sheet)
        }
        for (sheet in listOf(HomeSheet.Zone2, HomeSheet.Sources(ZoneId.ZONE2), HomeSheet.Sleep(ZoneId.ZONE2))) {
            report(app(film))
            model.openSheet(sheet)
            report(off)
            assertEquals(sheet, model.state.value.sheet)
        }
    }

    @Test
    fun `an own turn, a list and the arranging keep the page`() {
        val model = model()
        report(app(film))
        model.openSheet(HomeSheet.Sources(ZoneId.MAIN))
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
        model.closeSheet()
        model.startArranging()
        report(app(film))
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
        model.endArranging()
        model.turnTo(PageId.Music)
        report(app(film))
        assertEquals(PageId.Music, model.page.id)
        dispatcher.scheduler.advanceTimeBy(PageJump.AFTER_TURNING)
        report(app(turntable))
        report(app(film))
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `every step of the arranging is saved, and undone until the end of it`() {
        val model = model()
        model.startArranging()
        model.add(TileKind.Sleep)
        model.move(TileKind.Sleep, 0)
        model.remove(TileKind.Sound)
        settle()
        assertEquals(listOf(TileKind.Sleep, TileKind.Picture), model().page.tiles.take(2).map { it.kind })
        model.undo()
        assertEquals(listOf(TileKind.Sleep, TileKind.Sound), model.page.tiles.take(2).map { it.kind })
        model.load(Template.DataSheet)
        model.undo()
        assertEquals(TileKind.Sleep, model.page.tiles.first().kind)
        model.endArranging()
        assertFalse(model.state.value.pages.canUndo)
        settle()
        assertEquals(model.page, model().page)
    }

    @Test
    fun `a page arranged from elsewhere stays for a moment, like one turned to`() {
        val model = model()
        report(app(film))
        model.arrangePage(PageId.Music)
        assertTrue(model.state.value.isArranging)
        model.endArranging()
        report(app(turntable))
        report(app(film))
        assertEquals(PageId.Music, model.page.id)
    }

    @Test
    fun `the signal page is not arranged, from wherever it is tried`() {
        val model = model()
        model.turnTo(PageId.Signal)
        val before = model.state.value
        model.startArranging()
        model.arrangePage(PageId.Signal)
        model.add(TileKind.Sleep)
        model.load(Template.Cinema)
        model.rename("Values")
        model.hidePage()
        assertEquals(before, model.state.value)
    }

    @Test
    fun `back from the signal leads to the page of tiles before it`() {
        val model = model()
        assertFalse(model.back())
        model.turnTo(PageId.Music)
        assertFalse(model.back())
        model.turnTo(PageId.Signal)
        model.turnTo(PageId.Signal)
        assertTrue(model.back())
        assertEquals(PageId.Music, model.page.id)
    }

    @Test
    fun `back from the signal leads to the first page while the one before is unknown or hidden`() {
        model().run {
            setOpening(OpeningPage.Last)
            turnTo(PageId.Signal)
        }
        settle()
        val restarted = model()
        assertEquals(PageId.Signal, restarted.page.id)
        assertTrue(restarted.back())
        assertEquals(PageId.Cinema, restarted.page.id)

        restarted.hidePage()
        restarted.turnTo(PageId.Signal)
        assertTrue(restarted.back())
        assertEquals(PageId.Music, restarted.page.id)
    }

    @Test
    fun `back from the signal counts as a turn of the user's own`() {
        val model = model()
        report(app(film))
        model.turnTo(PageId.Signal)
        dispatcher.scheduler.advanceTimeBy(PageJump.AFTER_TURNING)
        model.back()
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
    }

    private val saved get() = SettingsStore(folder.root).home.page

    /** The app was last left on the signal and opens there again. */
    private fun restartedAtSignal(source: SourceView?): HomeModel {
        connection.value = app()
        model().run {
            setOpening(OpeningPage.Last)
            turnTo(PageId.Signal)
        }
        settle()
        connection.value = source?.let(::appLastAt) ?: app()
        return model()
    }

    @Test
    fun `beside the signal the page of tiles shown last is there, and the signal again without it`() {
        val model = model()
        model.turnTo(PageId.Music)
        model.turnTo(PageId.Signal)
        model.setSignalBeside(true)
        assertEquals(PageId.Music, model.page.id)
        assertEquals(listOf(PageId.Cinema, PageId.Music), model.state.value.shown.map { it.id })
        assertFalse("back leaves the app from here", model.back())
        settle()
        assertEquals(PageId.Signal, saved)
        model.setSignalBeside(false)
        assertEquals(PageId.Signal, model.page.id)
        assertEquals(PageId.entries, model.state.value.shown.map { it.id })
    }

    @Test
    fun `a page chosen beside the signal stays without it`() {
        val model = model()
        model.turnTo(PageId.Signal)
        model.setSignalBeside(true)
        model.turnTo(PageId.Music)
        model.setSignalBeside(false)
        assertEquals(PageId.Music, model.page.id)
    }

    @Test
    fun `after a restart the page beside the signal goes with the source`() {
        val model = restartedAtSignal(turntable)
        model.setSignalBeside(true)
        assertEquals(PageId.Music, model.page.id)
        report(app(film))
        assertEquals("the source of now", PageId.Cinema, model.page.id)
        model.setFollowsSource(false)
        report(app(turntable))
        assertEquals("one chosen later turns no page by itself", PageId.Cinema, model.page.id)
    }

    @Test
    fun `after a restart without a known source the first page is beside the signal`() {
        val model = restartedAtSignal(source = null)
        model.setSignalBeside(true)
        assertEquals(PageId.Cinema, model.page.id)
        model.hidePage()
        assertEquals(PageId.Music, model.page.id)
    }

    @Test
    fun `a source chosen while only the signal was there counts once the tiles come`() {
        val model = restartedAtSignal(film)
        report(app(film))
        report(app(turntable))
        model.setSignalBeside(true)
        assertEquals(PageId.Music, model.page.id)
    }

    @Test
    fun `a list opened beside the signal since the start keeps the page`() {
        val model = restartedAtSignal(film)
        model.setSignalBeside(true)
        model.openSheet(HomeSheet.Zone2)
        report(app(turntable))
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `beside the signal the page follows the source, and the signal stays the page saved`() {
        val model = model()
        report(app(film))
        model.turnTo(PageId.Signal)
        dispatcher.scheduler.advanceTimeBy(PageJump.AFTER_TURNING)
        model.setSignalBeside(true)
        report(app(turntable))
        assertEquals(PageId.Music, model.page.id)
        settle()
        assertEquals(PageId.Signal, saved)
    }

    @Test
    fun `tiles arranged beside the signal stay on the screen when it goes`() {
        val model = model()
        model.turnTo(PageId.Signal)
        model.setSignalBeside(true)
        model.startArranging()
        assertTrue(model.state.value.isArranging)
        model.setSignalBeside(false)
        assertEquals(PageId.Cinema, model.page.id)
        model.add(TileKind.Sleep)
        assertTrue(model.page.tiles.any { it.kind == TileKind.Sleep })
        model.endArranging()
        assertEquals(PageId.Signal, model.page.id)
    }

    @Test
    fun `a hidden page gives way and comes back on the screen`() {
        val model = model()
        model.hidePage()
        assertEquals(PageId.Music, model.page.id)
        model.showPage(PageId.Cinema)
        assertEquals(PageId.Cinema, model.page.id)
    }

    @Test
    fun `a page nobody arranged leaves out what this receiver does not have`() {
        val without = receiverView().let { it.copy(sound = it.sound.copy(room = RoomCorrection.None)) }
        val model = model()
        report(app().copy(view = without))
        assertFalse(model.page.tiles.any { it.kind == TileKind.RoomCorrection })
        model.resize(TileKind.Sound)
        settle()
        report(app())
        assertFalse(model.page.tiles.any { it.kind == TileKind.RoomCorrection })
        assertEquals(Template.Music.tiles, model.state.value.pages[PageId.Music].tiles)
    }

    @Test
    fun `sources used are remembered for each receiver, the ones before the restart too`() {
        val model = model()
        report(app(film))
        report(app(turntable))
        assertEquals(listOf("PHONO", "MPLAY"), model.state.value.recentSources)
        report(app(source("CD")).copy(receiver = "Den"))
        assertEquals(listOf("CD"), model.state.value.recentSources)
        connection.value = app(source("TV"))
        val next = model()
        assertEquals(listOf("TV", "PHONO", "MPLAY"), next.state.value.recentSources)
    }

    @Test
    fun `a cover is loaded once and asked for again when it did not arrive`() {
        val playing = app().copy(view = receiverView().copy(playing = song("Slow River").copy(coverUrl = COVER)))
        val model = model()
        report(playing)
        assertNull(model.state.value.cover)
        pictures = mapOf(COVER to picture(0xFFC23B5E.toInt()))
        report(playing.copy(connection = ConnectionState.Connecting))
        report(playing)
        val cover = model.state.value.cover
        assertEquals(64, cover?.picture?.width)
        assertNotNull(cover?.hue)
        report(app())
        assertNull(model.state.value.cover)
        report(playing)
        assertEquals(cover, model.state.value.cover)
        assertEquals(listOf(COVER, COVER), loaded)
    }

    /** A disk whose threads are never as quick as one another: the newest work is done first. */
    private inner class HastyDisk : CoroutineDispatcher() {
        private val waiting = ArrayDeque<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            waiting.addLast(block)
        }

        fun workOff() {
            do {
                waiting.removeLastOrNull()?.run()
                settle()
            } while (waiting.isNotEmpty())
        }
    }

    @Test
    fun `the last change is the one saved, however the disk orders its work`() {
        val disk = HastyDisk()
        val model = model(disk)
        disk.workOff()
        model.setBrightness(Brightness.Dark)
        model.setBrightness(Brightness.Light)
        settle()
        disk.workOff()
        assertEquals(Brightness.Light, SettingsStore(folder.root).home.brightness)
    }

    @Test
    fun `what cannot be saved is said`() {
        val model = model()
        folder.delete()
        model.add(TileKind.Sleep)
        settle()
        assertEquals(listOf<Notice>(Notice.SettingsNotSaved), notices)
        assertTrue(model.page.tiles.any { it.kind == TileKind.Sleep })
    }
}
