package io.github.varitras.denoncontrol.ui.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.value
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.tiles.TileSize
import io.github.varitras.denoncontrol.ui.Phone
import io.github.varitras.denoncontrol.ui.contentOf
import io.github.varitras.denoncontrol.ui.parts.FittingText
import io.github.varitras.denoncontrol.ui.theme.TileType
import java.util.Locale
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** How one picture of all tiles is taken. */
private data class Look(
    val scene: ReceiverView = Scenes.film,
    val fontScale: Float = 1f,
    val isDark: Boolean = true,
    val locale: Locale = Locale.GERMAN,
    /** The whole page. */
    val width: Dp = 411.dp,
    val isTight: Boolean = false,
    val hasCover: Boolean = true
)

@RunWith(RobolectricTestRunner::class)
class HomeTileTest {
    @get:Rule
    val screen = createComposeRule()

    private val tiles = TileKind.entries.flatMap { kind -> kind.sizes.map { Tile(kind, it) } }
    private var look by mutableStateOf(Look())

    private val Tile.tag get() = "$kind ${size.width}x${size.height}"

    @Composable
    private fun Phone(look: Look, content: @Composable () -> Unit) =
        Phone(look.fontScale, look.locale, look.isDark, content)

    /** Every tile in every size, as large as the page has room for it. */
    @Composable
    private fun AllTiles(look: Look, tapped: (String) -> Unit = { error("not expected: $it") }) = Phone(look) {
        val content = contentOf(look.scene, look.hasCover, tapped = tapped)
        val row = rowHeight(if (look.isTight) 0.dp else 5_000.dp, rows = 1)
        val column = (look.width - 24.dp) / 4
        Column(Modifier.verticalScroll(rememberScrollState())) {
            tiles.forEach { tile ->
                val width = column * tile.size.width - 8.dp
                val height = row * tile.size.height - 8.dp
                HomeTile(
                    tile,
                    content,
                    isArranging = false,
                    Modifier.testTag(tile.tag).requiredWidth(width).requiredHeight(height)
                )
            }
        }
    }

    private fun nodeOf(tag: String) = screen.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode()

    private fun problems(looks: List<Look>, mayEndInDots: Boolean = false): List<String> {
        screen.setContent { AllTiles(look) }
        return looks.flatMap { next ->
            look = next
            screen.waitForIdle()
            val name = "${next.scene.main.source?.token} x${next.fontScale} ${next.width} " +
                "${next.locale} tight=${next.isTight} cover=${next.hasCover}"
            tiles.flatMap { tile -> nodeOf(tile.tag).textProblems(mayEndInDots).map { "${tile.tag}: $it [$name]" } }
        }
    }

    private fun looks(vararg scenes: ReceiverView): List<Look> = scenes.flatMap { scene ->
        listOf(1f, 1.3f, 2f).flatMap { fontScale ->
            listOf(320.dp, 360.dp, 411.dp).flatMap { width ->
                listOf(Locale.GERMAN, Locale.ENGLISH).flatMap { locale ->
                    listOf(true, false).map { other ->
                        // Colours and covers do not change where text is; both are seen in every size.
                        Look(scene, fontScale, isDark = other, locale, width, isTight = other, hasCover = other)
                    }
                }
            }
        }
    }

    private fun assertNone(problems: List<String>) =
        assertEquals(problems.shuffled(Random(1)).take(25).joinToString("\n"), 0, problems.size)

    @Test
    fun `no tile cuts anything off, in any size, language and text size`() = assertNone(
        problems(
            looks(
                Scenes.film,
                Scenes.game,
                Scenes.television,
                Scenes.playerOff,
                Scenes.waitingForMusic,
                Scenes.music,
                Scenes.nothing
            )
        )
    )

    @Test
    fun `names of any length end in dots at worst`() =
        assertNone(problems(looks(Scenes.longNames, Scenes.longNamesWithoutTitle), mayEndInDots = true))

    @Test
    fun `text that is cut off, leaves its tile or lies over other text is found`() {
        screen.setContent {
            Phone(look) {
                Column {
                    Box(Modifier.testTag("cut").size(60.dp)) {
                        Text("Dolby Atmos in the cinema", maxLines = 1, softWrap = false)
                    }
                    Box(Modifier.testTag("low").size(60.dp, 9.dp)) { Text("Atmos") }
                    Box(Modifier.testTag("dots").size(60.dp)) {
                        FittingText("Dolby Atmos in the cinema", TileType.value)
                    }
                    Box(Modifier.testTag("word").size(30.dp, 200.dp)) { Text("Farbtiefe") }
                    Box(Modifier.testTag("outside").size(40.dp)) { Text("Atmos", Modifier.requiredWidth(80.dp)) }
                    Box(Modifier.testTag("over").size(80.dp)) {
                        Text("Atmos")
                        Text("7.1.4")
                    }
                    Box(Modifier.testTag("fine").size(80.dp)) { Text("Atmos") }
                }
            }
        }
        for ((tag, problem) in listOf(
            "cut" to "is cut off",
            "low" to "is cut off",
            "dots" to "ends in dots",
            "word" to "breaks in a word",
            "outside" to "leaves its tile",
            "over" to "lies over"
        )) {
            val found = nodeOf(tag).textProblems()
            assertTrue("$tag: $found", found.any { problem in it })
        }
        assertEquals(emptyList<String>(), nodeOf("fine").textProblems())
        assertEquals(emptyList<String>(), nodeOf("dots").textProblems(mayEndInDots = true))
    }

    private fun wordsOf(kind: TileKind, size: TileSize, scene: ReceiverView): List<String> {
        look = Look(scene, locale = Locale.GERMAN)
        screen.waitForIdle()
        return nodeOf(Tile(kind, size).tag).words()
    }

    @Test
    fun `every tile says what the receiver told`() {
        screen.setContent { AllTiles(look) }
        fun words(kind: TileKind, width: Int, height: Int, scene: ReceiverView) =
            wordsOf(kind, TileSize(width, height), scene)
        assertEquals(
            listOf("Bild", "4K60", "Rein", "1080p60", "HDR", "–", "Tiefe", "8 Bit", "Farbe", "4:4:4"),
            words(TileKind.Picture, 2, 2, Scenes.game)
        )
        assertEquals(listOf("Auflösung", "1080p60 → 4K60"), words(TileKind.Resolution, 2, 1, Scenes.game))
        assertEquals(listOf("Auflösung", "→ 4K60"), words(TileKind.Resolution, 1, 1, Scenes.game))
        assertEquals(listOf("Auflösung", "Kein Bild"), words(TileKind.Resolution, 2, 1, Scenes.television))
        assertEquals(listOf("Abtastrate", "44,1 kHz"), words(TileKind.SampleRate, 2, 1, Scenes.music))
        val analogue = Scenes.music.run { copy(signal = signal.copy(sampleRate = Reading.NoSignal)) }
        assertEquals(listOf("Abtastrate", "–"), words(TileKind.SampleRate, 2, 1, analogue))
        val silent = analogue.run { copy(signal = signal.copy(format = Reading.NoSignal)) }
        assertEquals(listOf("Abtastrate", "Kein Signal"), words(TileKind.SampleRate, 2, 1, silent))
        assertEquals(listOf("Raumkorrektur", "Dirac 1: Sofa"), words(TileKind.RoomCorrection, 2, 1, Scenes.film))
        assertEquals(
            listOf("Raumkorrektur", "Nicht eingemessen"),
            words(TileKind.RoomCorrection, 4, 1, Scenes.television)
        )
        assertEquals(listOf("Zone 2", "Wie Hauptzone, 40"), words(TileKind.Zone2, 2, 1, Scenes.film))
        assertEquals(listOf("Zone 2", "Aus"), words(TileKind.Zone2, 1, 1, Scenes.television))
        assertEquals(listOf("Einschlaf-Timer", "90 min"), words(TileKind.Sleep, 2, 1, Scenes.film))
        assertEquals(listOf("Verlauf", "Noch kein Wechsel"), words(TileKind.History, 4, 2, Scenes.music))
        assertEquals(listOf("OK", "Zurück", "Setup"), words(TileKind.Remote, 2, 2, Scenes.film))
        assertEquals(
            listOf("Info", "Kanalpegel", "Optionen", "OK", "Zurück", "Setup"),
            words(TileKind.Remote, 4, 3, Scenes.film)
        )
        val playing = words(TileKind.NowPlaying, 4, 4, Scenes.music)
        assertEquals(listOf("Paper Boats", "Nora Vale · North Window", "PCM · 44,1 kHz"), playing)
        assertEquals("Media Player", words(TileKind.NowPlaying, 4, 4, Scenes.film).first())
        val sources = words(TileKind.Sources, 4, 1, Scenes.music)
        assertEquals(listOf("CBL/SAT", "Media Player", "Game", "TV Audio", "Alle"), sources)
        assertEquals(listOf("Quelle", "HEOS"), words(TileKind.Sources, 2, 1, Scenes.music))
    }

    @Test
    fun `a source without any signal is not called one with sound only`() {
        screen.setContent { AllTiles(look) }
        fun words(kind: TileKind, width: Int, height: Int) =
            wordsOf(kind, TileSize(width, height), Scenes.playerOff).filter { it.isNotEmpty() }
        assertEquals(listOf("Bild", "Kein Signal"), words(TileKind.Picture, 2, 2))
        assertEquals(listOf("Media Player", "Signal", "Kein Signal"), words(TileKind.NowPlaying, 4, 4))
        assertEquals(listOf("Media Player", "Kein Signal"), words(TileKind.NowPlaying, 4, 2))
        assertEquals(listOf("Media Player", "Kein Signal"), words(TileKind.NowPlaying, 2, 2))
        assertEquals(listOf("Media Player", "Kein Signal"), words(TileKind.NowPlaying, 4, 1))
        val off = Scenes.film.history.first().copy(
            format = Reading.NoSignal,
            channels = value("2.0"),
            resolution = Reading.NoSignal,
            sampleRate = Reading.NoSignal
        )
        val history = wordsOf(TileKind.History, TileSize(4, 2), Scenes.playerOff.copy(history = listOf(off)))
        assertTrue("channels of no signal say nothing: $history", "Kein Signal" in history)
        val soundOnly = wordsOf(TileKind.NowPlaying, TileSize(4, 4), Scenes.television)
        assertTrue("$soundOnly", "Diese Quelle liefert nur Ton" in soundOnly)
    }

    @Test
    fun `without a title HEOS offers to choose music, once it said that it plays nothing`() {
        screen.setContent { AllTiles(look) }
        for ((width, height) in listOf(4 to 4, 4 to 2, 2 to 2, 4 to 1)) {
            val words = wordsOf(TileKind.NowPlaying, TileSize(width, height), Scenes.waitingForMusic)
            assertEquals("$width x $height", listOf("Musik auswählen", "HEOS"), words)
        }
        val notTold = wordsOf(TileKind.NowPlaying, TileSize(4, 1), Scenes.music.copy(playing = null))
        assertEquals("HEOS", notTold.first())
        assertFalse(contentOf(Scenes.waitingForMusic, isPlayingOld = true).isWaitingForMusic)
    }

    @Test
    fun `only what this connection told looks current`() {
        fun current(content: HomeContent) = TileKind.entries.filter { isCurrent(it, content) }
        val reading = contentOf(Scenes.music, isCurrent = false, takesSource = true, knowsSource = false)
        assertEquals("the source can be chosen, but the one shown is old", emptyList<TileKind>(), current(reading))
        val withSource = contentOf(Scenes.music, isCurrent = false, takesSource = true, knowsSource = true)
        assertEquals(listOf(TileKind.Sources), current(withSource))
        val withOldTitle = contentOf(Scenes.music, isPlayingOld = true)
        assertEquals(TileKind.entries - TileKind.NowPlaying, current(withOldTitle))
        assertEquals(TileKind.entries, current(contentOf(Scenes.music)))
    }

    @Test
    fun `a tile the receiver cannot fill says so`() {
        screen.setContent { AllTiles(look) }
        val without = Scenes.film.copy(zone2 = null)
        val words = wordsOf(TileKind.Zone2, TileSize(2, 1), without)
        assertEquals(listOf("Zone 2", "Bietet der Receiver nicht an"), words)
    }

    /** Everything on a tile that can be tapped, apart from what waits for the receiver. */
    private fun SemanticsNode.buttons(): List<SemanticsNode> = (listOf(this) + children.flatMap { it.buttons() })
        .distinctBy { it.id }
        .filter { SemanticsActions.OnClick in it.config && SemanticsProperties.Disabled !in it.config }

    @Test
    fun `every key of the remote control has room for a finger, on the smallest usual phone and in large type`() {
        screen.setContent { AllTiles(look) }
        val least = with(screen.density) { 48.dp.toPx() }
        for ((fontScale, isTight) in listOf(1f to true, 2f to true, 2f to false)) {
            look = Look(fontScale = fontScale, width = 360.dp, isTight = isTight)
            screen.waitForIdle()
            for ((size, count) in listOf(TileSize(2, 2) to 7, TileSize(4, 3) to 10)) {
                val keys = nodeOf(Tile(TileKind.Remote, size).tag).buttons()
                assertEquals(count, keys.size)
                for (key in keys) assertTrue("$size ${key.size}", minOf(key.size.width, key.size.height) >= least)
            }
        }
    }

    @Test
    fun `whatever can be tapped on a tile does something`() {
        val tapped = mutableListOf<String>()
        screen.setContent { AllTiles(look, tapped::add) }
        for (scene in listOf(Scenes.film, Scenes.television, Scenes.music, Scenes.waitingForMusic, Scenes.nothing)) {
            look = Look(scene)
            screen.waitForIdle()
            for (tile in tiles) {
                val buttons = nodeOf(tile.tag).buttons()
                for (button in buttons) {
                    tapped.clear()
                    screen.runOnIdle { button.config[SemanticsActions.OnClick].action?.invoke() }
                    assertEquals("${tile.tag} ${button.words()}", 1, tapped.size)
                }
                val opensSignal = tile.kind in setOf(TileKind.Sound, TileKind.History)
                if (opensSignal) assertEquals(tile.tag, listOf("signal"), tapped)
                val opensMusic = tile.kind == TileKind.NowPlaying && scene == Scenes.waitingForMusic
                if (opensMusic) assertEquals(tile.tag, listOf("library"), tapped)
            }
        }
    }
}
