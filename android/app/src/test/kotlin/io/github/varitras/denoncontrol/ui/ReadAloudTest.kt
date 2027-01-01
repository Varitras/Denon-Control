package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.test.SemanticsNodeInteractionCollection
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.performClick
import io.github.varitras.denoncontrol.core.GridCellView
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.MusicSearchKind
import io.github.varitras.denoncontrol.core.MusicSection
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.ZoneId
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.RADIO
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.album
import io.github.varitras.denoncontrol.receiver.favourite
import io.github.varitras.denoncontrol.receiver.folder
import io.github.varitras.denoncontrol.receiver.pageOf
import io.github.varitras.denoncontrol.receiver.service
import io.github.varitras.denoncontrol.tiles.HomeSheet
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.Template
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** High enough that whole pages are laid out. */
private const val GERMAN = "de-w411dp-h2600dp-xhdpi"

/** The scrim behind a sheet and the handle on it. */
private val PARTS_OF_MATERIAL = setOf("Tabelle schließen", "Ziehpunkt")

/** The app as a screen reader tells it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = GERMAN)
class ReadAloudTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun start(view: ReceiverView) {
        show(link)
        tell(view)
    }

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun turnTo(page: String) {
        screen.onNode(hasText(page) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private val roots: SemanticsNodeInteractionCollection get() = screen.onAllNodes(isRoot(), useUnmergedTree = true)

    private fun listen(name: String): List<String> = stops()
        .filterNot { it.words in PARTS_OF_MATERIAL }
        .flatMap { it.problems(screen.density) }
        .map { "$name: $it" }

    @Test
    fun `every control has a name, a role and room for a finger`() {
        start(Scenes.film)
        val problems = mutableListOf<String>()
        for (page in PageId.entries) {
            screen.runOnIdle { home.turnTo(page) }
            problems += listen("$page")
        }
        tell(Scenes.music)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        problems += listen("music")
        tell(Scenes.film)
        for (page in listOf("Bibliothek", "Klang", "Mehr")) {
            turnTo(page)
            problems += listen(page)
        }
        turnTo("Klang")
        for (tab in listOf("Modus", "Pegel", "Raum")) {
            turnTo(tab)
            problems += listen(tab)
        }
        tap("Graphic EQ")
        // Nine of them have to stand side by side.
        problems += listen("Graphic EQ").filterNot { "Hz [" in it && "is too small" in it }
        for (part in listOf("Aussehen", "Über die App")) {
            turnTo("Mehr")
            tap(part)
            problems += listen(part)
        }
        turnTo("Start")
        for (sheet in listOf(
            HomeSheet.Sources(ZoneId.MAIN),
            HomeSheet.SoundModes,
            HomeSheet.DiracSlots,
            HomeSheet.Zone2,
            HomeSheet.Sleep(ZoneId.MAIN),
            HomeSheet.Remote
        )) {
            screen.runOnIdle { home.openSheet(sheet) }
            problems += listen("$sheet")
            screen.runOnIdle { home.closeSheet() }
        }
        screen.runOnIdle { home.startArranging() }
        problems += listen("arranging")
        assertEquals(problems.joinToString("\n"), 0, problems.size)
    }

    @Test
    fun `the music has a name, a role and room for a finger on everything`() {
        val sections = link.music.sections
        sections[MusicSection.FAVOURITES] = pageOf(listOf(favourite("Radio North", 1, "Jazz")), total = 130)
        link.music.services = listOf(service("Radio", RADIO))
        link.music.pages["Radio 0"] = pageOf(listOf(folder("Jazz"), album("Open Water")))
        link.music.searchKinds[RADIO] = listOf(MusicSearchKind(1, "Station"), MusicSearchKind(2, "Album"))
        start(Scenes.station)
        turnTo("Bibliothek")
        val problems = listen("favourites").toMutableList()
        val favourites = stops().map { "$it" }
        listOf("Bibliothek [selected, Tab]", "Bibliothek [heading]", "Klang [not selected, Tab]").forEach {
            assertTrue("$it in $favourites", it in favourites)
        }
        assertTrue("$favourites", favourites.none { "Zurück" in it })
        listOf("Radio North, Jazz [Button]", "Mehr zu Radio North [Button]", "+ 129 weitere []").forEach {
            assertTrue("$it in $favourites", it in favourites)
        }
        tap("Dienste")
        tap("Radio")
        problems += listen("service")
        assertEquals(problems.joinToString("\n"), 0, problems.size)
    }

    private fun stops(): List<Stop> {
        screen.waitForIdle()
        return roots.fetchSemanticsNodes().flatMap { Stop.allOf(it) }
    }

    @Test
    @Config(qualifiers = "de-w320dp-h700dp-xhdpi")
    fun `the player's buttons keep their room on the narrowest phone`() {
        start(Scenes.music)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tap("Paper Boats")
        val problems = listen("player")
        assertTrue(stops().any { it.words == "Wiederholen" })
        assertEquals(problems.joinToString("\n"), 0, problems.size)
    }

    @Test
    fun `a tile is one sentence, with its arranging as an action`() {
        start(Scenes.game)
        screen.runOnIdle {
            home.turnTo(PageId.Music)
            home.load(Template.DataSheet)
        }
        val words = stops().map { it.words }
        assertTrue(
            words.toString(),
            words.any {
                it.startsWith("Signal, Kanäle, 7.1, Auflösung, 1080p60 am Eingang, 4K60 am Ausgang, HDR, unbekannt")
            }
        )
        screen.runOnIdle { home.turnTo(PageId.Cinema) }
        val tiles = stops().filter { it.actions == listOf("Startseite einrichten") }.map { it.words }
        assertEquals(home.state.value.page.tiles.size, tiles.size)
        assertTrue("$tiles", tiles.containsAll(listOf("Klangmodus, Spiel", "Quellen", "Schnellwahl")))
        assertTrue("$tiles", "Bild, 4K60, Rein, 1080p60, HDR, unbekannt, Tiefe, 8 Bit, Farbe, 4:4:4" in tiles)
    }

    @Test
    fun `the tables and the speakers of the signal page speak for themselves`() {
        val speakers = listOf("C" to true, "SL" to true, "SR" to false).mapIndexed { column, (label, isActive) ->
            GridCellView(label, 0u, column.toUByte(), isActive)
        }
        val signal = Scenes.game.signal.copy(speakers = speakers)
        start(Scenes.game.copy(headphones = Headphones.NONE, signal = signal))
        turnTo("Signal")
        val stops = stops().map { "$it" }
        for (stop in listOf(
            "Quelle, Game []",
            "Aktive Lautsprecher [heading]",
            "Farbraum, RGB am Eingang, YCbCr 4:4:4 am Ausgang []",
            "Auflösung bis, unbekannt []",
            "Aktiv: Center, Surround links []"
        )) {
            assertTrue("$stop in ${stops.joinToString("\n")}", stop in stops)
        }
    }
}
