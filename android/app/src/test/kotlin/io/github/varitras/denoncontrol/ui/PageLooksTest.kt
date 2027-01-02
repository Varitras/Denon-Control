package io.github.varitras.denoncontrol.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.SavedStateHandle
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.MusicException
import io.github.varitras.denoncontrol.core.MusicItem
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.MusicStep
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.music.FailedRead
import io.github.varitras.denoncontrol.music.MusicLevel
import io.github.varitras.denoncontrol.music.MusicModel
import io.github.varitras.denoncontrol.music.MusicPlace
import io.github.varitras.denoncontrol.music.MusicState
import io.github.varitras.denoncontrol.music.MusicTab
import io.github.varitras.denoncontrol.music.Pictures
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.RADIO
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.receiver.album
import io.github.varitras.denoncontrol.receiver.equalizer
import io.github.varitras.denoncontrol.receiver.favourite
import io.github.varitras.denoncontrol.receiver.folder
import io.github.varitras.denoncontrol.receiver.isSoundOnlyInTests
import io.github.varitras.denoncontrol.receiver.station
import io.github.varitras.denoncontrol.settings.HomeSettings
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.settings.VolumeKeys
import io.github.varitras.denoncontrol.tiles.Covers
import io.github.varitras.denoncontrol.tiles.HomeModel
import io.github.varitras.denoncontrol.tiles.HomePages
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.ui.home.ArrangeBar
import io.github.varitras.denoncontrol.ui.home.HomeContent
import io.github.varitras.denoncontrol.ui.home.RunningZone2
import io.github.varitras.denoncontrol.ui.home.textProblems
import io.github.varitras.denoncontrol.ui.home.words
import io.github.varitras.denoncontrol.ui.more.AboutPage
import io.github.varitras.denoncontrol.ui.more.AppearancePage
import io.github.varitras.denoncontrol.ui.more.DeviceSettings
import io.github.varitras.denoncontrol.ui.more.MoreActions
import io.github.varitras.denoncontrol.ui.more.MorePage
import io.github.varitras.denoncontrol.ui.music.MusicPage
import io.github.varitras.denoncontrol.ui.player.PlayerPage
import io.github.varitras.denoncontrol.ui.player.QueueContent
import io.github.varitras.denoncontrol.ui.player.QueueOpening
import io.github.varitras.denoncontrol.ui.signal.SignalValues
import io.github.varitras.denoncontrol.ui.sound.EqualizerControls
import io.github.varitras.denoncontrol.ui.sound.SoundControls
import io.github.varitras.denoncontrol.ui.sound.SoundTab
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private enum class Shown {
    Signal,
    SoundMode,
    SoundLevels,
    SoundRoom,
    Equalizer,
    Player,
    Queue,
    More,
    Appearance,
    About,
    Standby,
    Volume,
    Arranging,
    Music
}

private data class PageLook(
    val page: Shown = Shown.Signal,
    val scene: ReceiverView = Scenes.film,
    val fontScale: Float = 1f,
    val isDark: Boolean = true,
    val locale: Locale = Locale.GERMAN,
    val width: Dp = 411.dp,
    val isCurrent: Boolean = true,
    val music: MusicState = MusicState(),
    val settings: HomeSettings = HomeSettings()
)

private const val PAGE = "page"

/** Far more than any page needs, so that all of it is laid out; the player fills one screen. */
private val WHOLE_PAGE = 9_000.dp
private val ONE_SCREEN = 760.dp

@RunWith(RobolectricTestRunner::class)
class PageLooksTest {
    @get:Rule
    val screen = createComposeRule()

    @get:Rule
    val folder = TemporaryFolder()

    private val volume = VolumeState(minimum = -80f, decibels = -37.5f, scale = VolumeScale.ABSOLUTE)
    private var look by mutableStateOf(PageLook())
    private val home by lazy {
        HomeModel(
            MutableStateFlow(AppState(volume)),
            SettingsStore(folder.root),
            Covers { null },
            ::isSoundOnlyInTests,
            tell = {},
            afterwards = CoroutineScope(Dispatchers.Unconfined),
            isNewStart = true,
            disk = Dispatchers.Unconfined
        )
    }

    private val musicModel by lazy {
        MusicModel(FakeReceiverLink(), MutableStateFlow(AppState(volume)), Pictures { null }, {}, SavedStateHandle())
    }

    @Composable
    private fun Page(look: PageLook) = Phone(look.fontScale, look.locale, look.isDark) {
        val content = contentOf(look.scene, isCurrent = look.isCurrent)
        val height = if (look.page == Shown.Player) ONE_SCREEN else WHOLE_PAGE
        // Without a scrolling parent nothing may be higher than the screen of the test.
        Box(Modifier.verticalScroll(rememberScrollState())) {
            Column(Modifier.testTag(PAGE).width(look.width).height(height)) { Content(look, content) }
        }
    }

    @Composable
    private fun Content(look: PageLook, content: HomeContent) = when (look.page) {
        Shown.Signal -> SignalValues(content, volume)

        Shown.Equalizer -> EqualizerControls(content)

        Shown.SoundMode -> SoundControls(SoundTab.Mode, content) {}

        Shown.SoundLevels -> SoundControls(SoundTab.Levels, content) {}

        Shown.SoundRoom -> SoundControls(SoundTab.Room, content) {}

        Shown.Player -> PlayerPage(content, close = {}, saveStation = {}, QueueOpening(isOpen = false, {}, {})) {}

        Shown.Queue -> QueueContent(content, checkNotNull(look.scene.playing))

        Shown.More -> MorePage(
            home.state.value.pages.pages,
            isOnLockScreen = true,
            VolumeKeys.Always,
            DeviceSettings(look.scene.settings, look.isCurrent, problem = null, content.controls),
            MoreActions({}, {}, {}, {}, {}, {})
        )

        Shown.Appearance -> AppearancePage(look.settings, home, openLanguage = {}, back = {})

        Shown.About -> AboutPage(openLink = {}, openLicences = {}, back = {})

        Shown.Music -> MusicPage(look.music, musicModel, back = {}, hasTabsBeside = false)

        Shown.Volume -> VolumeBar(volume, VolumeActions({}, {}, {}, {}, {}))

        Shown.Arranging -> ArrangeBar(home.state.value, home)

        Shown.Standby -> StatusPage(standbyStatus {}) { RunningZone2(content) }
    }

    private fun node(): SemanticsNode = screen.onNodeWithTag(PAGE, useUnmergedTree = true).fetchSemanticsNode()

    private fun see(next: PageLook): SemanticsNode {
        look = next
        screen.waitForIdle()
        return node()
    }

    private fun looks(page: Shown, vararg scenes: ReceiverView) = scenes.flatMap { scene ->
        listOf(1f, 2f).flatMap { fontScale ->
            listOf(320.dp, 360.dp, 411.dp).flatMap { width ->
                listOf(Locale.GERMAN, Locale.ENGLISH).flatMap { locale ->
                    listOf(true, false).map {
                        PageLook(page, scene, fontScale, isDark = it, locale, width, isCurrent = it)
                    }
                }
            }
        }
    }

    private fun assertLegible(looks: List<PageLook>, mayEndInDots: Boolean = false) {
        screen.setContent { Page(look) }
        val problems = looks.flatMap { next ->
            val page = see(next)
            assertTrue("$next shows nothing", page.words().isNotEmpty())
            page.textProblems(mayEndInDots).map { "$it [${next.page} x${next.fontScale} ${next.width} ${next.locale}]" }
        }
        assertEquals(problems.distinct().take(25).joinToString("\n"), 0, problems.size)
    }

    @Test
    fun `the signal page starts with its tables and names source and speakers there`() {
        screen.setContent { Page(look) }
        val words = see(PageLook()).words()
        assertEquals(words.joinToString(), "Bild", words.first())
        listOf("Fernseher", "macht daraus").forEach { assertTrue("$it in $words", it !in words) }
        listOf("Quelle", "Media Player", "Eingangssignal", "Aktive Lautsprecher", "LFE", "SW").forEach { told ->
            assertTrue("$told not in $words", words.any { told in it })
        }
    }

    private val soundPages = listOf(Shown.SoundMode, Shown.SoundLevels, Shown.SoundRoom)

    private val scenes =
        arrayOf(Scenes.film, Scenes.game, Scenes.television, Scenes.playerOff, Scenes.music, Scenes.nothing)

    @Test
    fun `the signal page cuts nothing off`() = assertLegible(looks(Shown.Signal, *scenes))

    @Test
    fun `the sound page cuts nothing off`() = assertLegible(soundPages.flatMap { looks(it, *scenes) })

    @Test
    fun `the equalizer cuts nothing off`() = assertLegible(
        looks(
            Shown.Equalizer,
            Scenes.film,
            Scenes.television,
            Scenes.film.copy(equalizer = equalizer(List(9) { -195 })),
            Scenes.film.copy(equalizer = equalizer(state = CurvesState.FAILED))
        )
    )

    @Test
    fun `the volume bar cuts nothing off`() = assertLegible(looks(Shown.Volume, Scenes.film))

    @Test
    fun `the bar above a page that is arranged cuts nothing off`() = assertLegible(looks(Shown.Arranging, Scenes.film))

    @Test
    fun `the player cuts nothing off`() = assertLegible(looks(Shown.Player, Scenes.music, Scenes.station))

    @Test
    fun `the queue cuts nothing off`() {
        val whole = Scenes.music.run { copy(playing = playing?.copy(queueComplete = true)) }
        val old = whole.copy(playing = whole.playing?.copy(queueStale = true))
        assertLegible(looks(Shown.Queue, whole, old))
    }

    private fun musicLooks(vararg states: MusicState) =
        states.flatMap { state -> looks(Shown.Music, Scenes.music).map { it.copy(music = state) } }

    private fun musicState(place: MusicPlace, vararg items: MusicItem) = MusicLevel(1, place, items.toList()).let {
        MusicState(levels = listOf(it.copy(isRead = true)), isReachable = true)
    }

    private val radio = MusicPlace.Folder(listOf(MusicStep.Source(RADIO, "Radio")))

    @Test
    fun `the music cuts nothing off`() {
        val favourites = MusicPlace.Account(MusicSection.FAVOURITES)
        val list = musicState(favourites, favourite("Radio North", 1, "Jazz"), favourite("News", 2))
        val folder = musicState(radio, folder("Jazz"), album("Open Water"), station("News", "Talk")).run {
            val kinds = listOf(MusicSearchKind(1, "Station"), MusicSearchKind(2, "Album"))
            val deeper = levels.single().copy(id = 2, next = 100u, searchKinds = kinds, readingFrom = 100u)
            copy(tab = MusicTab.Services, levels = levels + deeper)
        }
        val tracks = MusicPlace.Account(MusicSection.RECENT_TRACKS)
        val empty = musicState(tracks).copy(tab = MusicTab.Recent, recent = MusicSection.RECENT_TRACKS)
        val failed = musicState(MusicPlace.Services).run {
            val failure = FailedRead(MusicException.ServiceSignedOut(), 0u)
            copy(levels = levels.map { it.copy(failure = failure) }, isReachable = false)
        }
        assertLegible(musicLooks(list, folder, empty, failed))
    }

    @Test
    fun `long names of music end in dots at worst`() {
        val name = "An uncommonly long name that nobody would ever give to anything"
        val place = MusicPlace.Folder(listOf(MusicStep.Source(RADIO, name), MusicStep.Folder(name, name)))
        val state = musicState(place, station(name, name), album(name), folder(name))
        val levels = listOf(MusicLevel(2, radio)) + state.levels
        assertLegible(musicLooks(state.copy(levels = levels)), mayEndInDots = true)
    }

    @Test
    fun `the page More and what lies below it cut nothing off`() = assertLegible(
        listOf(Shown.More, Shown.Appearance, Shown.About).flatMap { looks(it, Scenes.film) }
    )

    private val longPageNames = HomeSettings(
        HomePages().rename(PageId.Cinema, "Filme auf der Leinwand 1").rename(PageId.Music, "Schallplatten & Tonband")
    )

    @Test
    fun `pages with long names can be read where the app is told to open with them`() = assertLegible(
        looks(Shown.Appearance, Scenes.film).map { it.copy(settings = longPageNames) }
    )

    @Test
    fun `what a switch says of a page names it as the user does`() {
        screen.setContent { Page(look) }
        val words = see(PageLook(Shown.Appearance, settings = longPageNames)).words().joinToString()
        val (music, cinema) = listOf("„Schallplatten & Tonband“", "„Filme auf der Leinwand 1“")
        assertTrue(words, "Seite $music und" in words && "Tonquellen $music, sonst $cinema" in words)
    }

    @Test
    fun `the pages to open with stand below one another where they have no room side by side`() {
        screen.setContent { Page(look) }
        fun top(name: String) = screen.onNodeWithText(name).getUnclippedBoundsInRoot().top
        see(PageLook(Shown.Appearance))
        assertEquals(top("Kino"), top("Musik"))
        see(PageLook(Shown.Appearance, fontScale = 2f))
        assertTrue(top("Passend zur Quelle") < top("Zuletzt benutzt") && top("Kino") < top("Musik"))
    }

    @Test
    fun `standby cuts nothing off`() = assertLegible(looks(Shown.Standby, Scenes.film))

    @Test
    fun `names of any length end in dots at worst`() = assertLegible(
        (soundPages + Shown.Signal + Shown.Player).flatMap { looks(it, Scenes.longNames) },
        mayEndInDots = true
    )

    @Test
    fun `the signal page names values, conversions and what the TV can show`() {
        screen.setContent { Page(look) }
        val words = see(PageLook(scene = Scenes.game)).words()
        for (text in listOf(
            "Game", "1080p60", "4K60", "RGB", "YCbCr 4:4:4",
            "AVR-X3800H", "42,5 (−37,5 dB)", "Fernseher an HDMI 1 unterstützt", "40 Gbit/s", "Bluetooth-Kopfhörer"
        )) {
            assertTrue("$text in $words", text in words)
        }
        val film = see(PageLook())
        assertTrue(film.words().toString(), "FWL" in film.words())
    }

    @Test
    fun `without a picture the page says so`() {
        screen.setContent { Page(look) }
        val words = see(PageLook(scene = Scenes.television)).words()
        assertTrue("Bild" in words)
        assertTrue("Diese Quelle liefert nur Ton" in words)
        val withoutSignal = see(PageLook(scene = Scenes.playerOff)).words()
        assertTrue("$withoutSignal", "Kein Signal" in withoutSignal)
        for (wrong in listOf("Diese Quelle liefert nur Ton", "Kein Bild")) {
            assertTrue("$wrong in $withoutSignal", wrong !in withoutSignal)
        }
        val none = Scenes.nothing.signal.copy(speakers = emptyList(), channelsOut = Reading.Unknown)
        assertTrue("–" in see(PageLook(scene = Scenes.nothing.copy(signal = none))).words())
    }
}
