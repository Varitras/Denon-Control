package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.Headphones
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RepeatMode
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.choice
import io.github.varitras.denoncontrol.receiver.level
import io.github.varitras.denoncontrol.receiver.queueItem
import io.github.varitras.denoncontrol.settings.AccentSource
import io.github.varitras.denoncontrol.settings.Brightness
import io.github.varitras.denoncontrol.settings.OpeningPage
import io.github.varitras.denoncontrol.settings.SettingsStore
import io.github.varitras.denoncontrol.tiles.PageId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** What has no room on the screen is there, but has to be scrolled to. */
@RunWith(RobolectricTestRunner::class)
class PagesTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun start(view: ReceiverView) {
        show(link)
        tell(view)
        link.calls.clear()
    }

    /** One of the four pages in the bar below, or of the start pages. */
    private fun turnTo(page: String) {
        screen.onNode(hasText(page) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private fun title(text: String) = screen.onNode(hasText(text) and isHeading())

    private fun tapScrolled(text: String) {
        screen.onNodeWithText(text).performScrollTo().performClick()
        screen.waitForIdle()
    }

    private fun describedAs(name: String) = screen.onNodeWithContentDescription(name)

    private fun slider(name: String) = screen.onNode(
        hasContentDescription(name) and SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress)
    )

    private fun standby(view: ReceiverView) = view.copy(main = view.main.copy(power = false))

    @Test
    fun `back leads up within a page, then to the start page`() {
        start(Scenes.film)
        turnTo("More")
        tap("About the app")
        tap("Licences: Rust parts")
        title("Licences: Rust parts").assertIsDisplayed()
        for (above in listOf("About the app", "More")) {
            goBack()
            title(above).assertIsDisplayed()
        }
        goBack()
        title(LIVING_ROOM).assertIsDisplayed()
        screen.onNode(hasText("Start") and isSelectable()).assertIsSelected()
    }

    @Test
    fun `a page is found again where it was left`() {
        start(Scenes.film)
        turnTo("Signal")
        val last = "TV on HDMI 2 supports"
        screen.onNodeWithText(last).performScrollTo().assertIsDisplayed()
        turnTo("Sound")
        turnTo("Start")
        screen.onNodeWithText(last).assertIsDisplayed()
    }

    @Test
    fun `tiles lead to the signal and to the player, and back`() {
        start(Scenes.film)
        tap("Dolby Atmos")
        screen.onNodeWithText("Colorimetry").assertIsDisplayed()
        goBack()
        screen.onNodeWithText("Cinema").assertIsSelected()
        assertFalse("back leaves the app from here", leadsBack)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tell(Scenes.music)
        tap("Paper Boats")
        describedAs("Close the player").assertIsDisplayed()
        describedAs("Volume").assertDoesNotExist()
        goBack()
        describedAs("Close the player").assertDoesNotExist()
        title(LIVING_ROOM).assertIsDisplayed()
    }

    @Test
    fun `back leaves the app while the start pages cannot be seen`() {
        start(Scenes.film)
        turnTo("Signal")
        assertTrue(leadsBack)
        tell(standby(Scenes.film))
        assertFalse(leadsBack)
    }

    @Test
    fun `what arrived before stands below the tables, five at most`() {
        val entry = Scenes.film.history.first()
        fun withHistory(size: Int) = Scenes.film.copy(
            history = List(size) { entry.copy(atUnixMs = entry.atUnixMs + (it * 60_000).toULong()) }
        )
        start(withHistory(0))
        turnTo("Signal")
        screen.onNodeWithText("No change yet").performScrollTo().assertIsDisplayed()
        tell(withHistory(7))
        screen.onNodeWithText("No change yet").assertDoesNotExist()
        screen.onAllNodes(hasText(":", substring = true) and hasText("Dolby", substring = true)).assertCountEquals(5)
    }

    @Test
    fun `another source is chosen in the open player`() {
        val chooser = SemanticsMatcher("chooses the source") {
            it.config.getOrNull(SemanticsActions.OnClick)?.label == "Choose a source"
        }
        start(Scenes.music)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        tap("Paper Boats")
        screen.onNode(chooser).performClick()
        tapScrolled("Game")
        assertEquals("source GAME1", link.calls.last())
        screen.onNodeWithText("Source").assertDoesNotExist()
    }

    @Test
    fun `HDMI values are asked for only while they are on the screen`() {
        start(Scenes.film)
        assertTrue("the picture is on the cinema page", link.showsHdmiValues)
        turnTo("Sound")
        assertFalse(link.showsHdmiValues)
        turnTo("Start")
        turnTo("Signal")
        assertTrue(link.showsHdmiValues)
        turnTo("Sound")
        assertFalse(link.showsHdmiValues)
        turnTo("Start")
        tell(standby(Scenes.film))
        assertFalse(link.showsHdmiValues)
    }

    @Test
    fun `channels and speakers stand where the receiver shows them`() {
        start(Scenes.film)
        turnTo("Signal")
        screen.onNodeWithText("Input signal").performScrollTo().assertIsDisplayed()
        screen.onNodeWithText("Active speakers").performScrollTo().assertIsDisplayed()
        fun place(label: String) =
            screen.onAllNodesWithText(label, useUnmergedTree = true).onLast().getUnclippedBoundsInRoot()
        val (left, center, right) = listOf("FL", "C", "FR").map(::place)
        assertTrue("$left $center $right", left.right < center.left && center.right < right.left)
        assertEquals(left.top, right.top)
        assertTrue(place("SW").bottom < left.top)
        val isInLine = place("SW").run { this.left < left.right && this.right > left.left }
        assertTrue("the subwoofer stands above the left speaker", isInLine)
        tell(Scenes.film.copy(headphones = Headphones.PLUGGED_IN))
        screen.onNodeWithText("Headphones plugged in").assertExists()
    }

    @Test
    fun `a signal whose channels are only counted shows no grid`() {
        val signal = Scenes.film.signal
        start(Scenes.film.copy(signal = signal.copy(channelsIn = Reading.Value("2.0"), arriving = emptyList())))
        turnTo("Signal")
        screen.onAllNodesWithText("LFE", useUnmergedTree = true).assertCountEquals(0)
        screen.onNodeWithText("Input signal").performScrollTo().assertIsDisplayed()
        assertTrue(screen.onAllNodesWithText("2.0").fetchSemanticsNodes().isNotEmpty())
    }

    @Test
    fun `every sound control asks the receiver for its own value`() {
        start(Scenes.film)
        turnTo("Sound")
        tap("Pure")
        tap("Dolby Atmos")
        tap("Stereo")
        tap("Whole room")
        for ((name, value) in listOf("Bass" to 3f, "Treble" to -2f, "Subwoofer 1" to 1.4f, "Subwoofer 2" to -6f)) {
            slider(name).performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(value) }
            screen.waitForIdle()
        }
        tapScrolled("High")
        tapScrolled("Tone control")
        val expected = listOf(
            "category PURE",
            "mode MUSIC Stereo",
            "dirac 2",
            "${LevelControl.Bass} 3.0",
            "${LevelControl.Treble} -2.0",
            "${LevelControl.Subwoofer(1u)} 1.5",
            "${LevelControl.Subwoofer(2u)} -6.0",
            "dialogue 3",
            "tone control false"
        )
        assertEquals(expected, link.calls)
    }

    @Test
    fun `a level let go shows what was asked for until the receiver tells its own`() {
        start(Scenes.film)
        turnTo("Sound")
        slider("Bass").performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(5f) }
        val said = { text: String -> SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, text) }
        screen.mainClock.advanceTimeBy(1_000)
        slider("Bass").assert(said("+5 dB"))
        screen.mainClock.advanceTimeBy(3_000)
        slider("Bass").assert(said("+2 dB"))
        slider("Bass").performSemanticsAction(SemanticsActions.SetProgress) { it(5f) }
        tell(Scenes.film.run { copy(sound = sound.copy(bass = level(4f))) })
        screen.waitForIdle()
        screen.mainClock.advanceTimeBy(4_000)
        slider("Bass").assert(said("+4 dB"))
    }

    @Test
    fun `what cannot be changed now is greyed, with the reason`() {
        start(Scenes.film)
        turnTo("Sound")
        screen.onNodeWithText(
            "The receiver does not take this while Dirac is on."
        ).performScrollTo().assertIsDisplayed()
        describedAs("Raise Center").assertIsNotEnabled()
        screen.onNodeWithText("Dirac 3: empty").assertIsNotEnabled()
        screen.onNodeWithText("The receiver does not offer this.").performScrollTo().assertIsDisplayed()

        tell(Scenes.television)
        for (name in listOf("Bass", "Treble")) slider(name).assertIsNotEnabled()
        assertEquals(2, screen.onAllNodesWithText("Works only while the tone control is on").fetchSemanticsNodes().size)
        screen.onNodeWithText("The receiver does not offer this now.").performScrollTo().assertIsDisplayed()
        screen.onNodeWithText("High").assertIsNotEnabled()
        slider("Subwoofer").assertIsEnabled()
        screen.onNodeWithText("Audyssey is not calibrated.").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun `a value that is still to come is a dash and not called missing`() {
        val toCome = BlockReason.NOT_READ_YET
        fun withBlock(block: BlockReason) = Scenes.film.copy(
            sound = Scenes.film.sound.copy(
                toneControl = null,
                bass = level(null, block),
                treble = level(null, block),
                dialogueEnhancer = choice(null, block),
                dynamicVolume = choice(null, block)
            )
        )
        start(withBlock(toCome))
        turnTo("Sound")
        screen.onAllNodesWithText("The receiver does not offer this.").assertCountEquals(0)
        screen.onAllNodesWithText("–").assertCountEquals(6)
        tell(withBlock(BlockReason.NOT_OFFERED))
        screen.onAllNodesWithText("The receiver does not offer this.").assertCountEquals(5)
    }

    @Test
    fun `the center takes steps only, and its level is unknown until told`() {
        start(Scenes.television)
        turnTo("Sound")
        slider("Center").assertDoesNotExist()
        val note = screen.onNodeWithText("The receiver tells the level only after a change.")
        note.performScrollTo().assertIsDisplayed()
        describedAs("Raise Center").performScrollTo().performClick()
        describedAs("Lower Center").performClick()
        assertEquals(listOf("${LevelControl.Center} up", "${LevelControl.Center} down"), link.calls)
        tell(Scenes.television.run { copy(sound = sound.copy(center = level(6f, step = 0.5f, stepsOnly = true))) })
        note.assertDoesNotExist()
        screen.onNodeWithText("+6.0 dB").assertExists()
        describedAs("Raise Center").assertIsNotEnabled()
        describedAs("Lower Center").assertIsEnabled()
    }

    @Test
    fun `Audyssey is only shown`() {
        start(Scenes.television)
        turnTo("Sound")
        screen.onNodeWithText("Audyssey MultEQ").performScrollTo().performClick()
        screen.onNodeWithText("Not calibrated").assertIsDisplayed()
        screen.onNodeWithText("Can be changed at the receiver only").assertExists()
        turnTo("Start")
        turnTo("Signal")
        tap("Receiver", isFirst = true)
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `in standby every page of values offers to switch on, and a running zone 2 stays usable`() {
        start(standby(Scenes.film))
        for (page in listOf("Library", "Sound", "Start")) {
            turnTo(page)
            screen.onNodeWithText("Standby").assertIsDisplayed()
            tap("Switch on")
            tap("Zone 2")
            describedAs("Louder").performClick()
            screen.runOnIdle { home.closeSheet() }
            screen.waitForIdle()
        }
        assertEquals(List(3) { listOf("power true", "step up in zone 2") }.flatten(), link.calls)
        tell(standby(Scenes.television))
        screen.onNodeWithText("Zone 2").assertDoesNotExist()
        turnTo("More")
        tap("Appearance")
        title("Appearance").assertIsDisplayed()
    }

    @Test
    fun `the lock screen is switched on and off on the page More`() {
        start(Scenes.film)
        turnTo("More")
        val row = screen.onNodeWithText("Lock screen")
        row.assertIsOff()
        row.performScrollTo().performClick()
        screen.waitForIdle()
        row.assertIsOn()
        assertTrue(connection.state.value.isOnLockScreen)
        row.performClick()
        screen.waitForIdle()
        row.assertIsOff()
    }

    @Test
    fun `without a connection every page keeps its values, says why and changes nothing`() {
        start(Scenes.film)
        tell(Scenes.film.copy(connection = Connection.Waiting(60_000u)))
        link.calls.clear()
        for (page in listOf("Signal", "Library", "Sound")) {
            turnTo(page)
            screen.onNodeWithText("Receiver not reachable").assertIsDisplayed()
            screen.onNodeWithText("Try now").assertIsEnabled()
        }
        screen.onNodeWithText("Pure").performScrollTo().assertIsNotEnabled()
        screen.onNodeWithText("Whole room").assertIsNotEnabled()
        slider("Bass").assertIsNotEnabled()
        screen.onNodeWithText("Tone control").assertIsNotEnabled()
        turnTo("Start")
        turnTo("Cinema")
        screen.onNodeWithText("Receiver not reachable").assertIsDisplayed()
        screen.onNodeWithText("Game").assertIsNotEnabled()
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `before a receiver answers for the first time every page says so`() {
        show(link)
        for (page in listOf("Start", "Library", "Sound")) {
            turnTo(page)
            screen.onNodeWithText("Connecting…").assertIsDisplayed()
        }
        turnTo("More")
        screen.onNodeWithText("Arrange the start page").performClick()
        screen.onNodeWithText("Cinema").assertDoesNotExist()
        screen.onNodeWithText("Receiver not connected").assertIsDisplayed()
    }

    @Test
    fun `after switching off the way back stays for five seconds`() {
        start(Scenes.film)
        describedAs("Switch off").performClick()
        screen.waitForIdle()
        tell(standby(Scenes.film))
        tap("On again")
        assertEquals(listOf("power false", "power true"), link.calls)
        screen.onNodeWithText("On again").assertDoesNotExist()

        tell(Scenes.film)
        screen.mainClock.autoAdvance = false
        describedAs("Switch off").performClick()
        screen.mainClock.advanceTimeBy(4_500)
        screen.onNodeWithText("On again").assertIsDisplayed()
        screen.mainClock.advanceTimeBy(1_500)
        screen.onNodeWithText("On again").assertDoesNotExist()
    }

    @Test
    fun `switched on another way, the offer goes`() {
        start(Scenes.film)
        describedAs("Switch off").performClick()
        screen.waitForIdle()
        tell(standby(Scenes.film))
        screen.onNodeWithText("On again").assertIsDisplayed()
        tap("Switch on")
        screen.onNodeWithText("On again").assertDoesNotExist()
        assertEquals(listOf("power false", "power true"), link.calls)
    }

    @Test
    fun `what was not switched off offers no way back`() {
        start(Scenes.film)
        link.outcome = CommandOutcome.Superseded
        describedAs("Switch off").performClick()
        screen.waitForIdle()
        screen.onNodeWithText("On again").assertDoesNotExist()
    }

    private fun openPlayer(view: ReceiverView) {
        start(view)
        screen.runOnIdle { home.turnTo(PageId.Music) }
        screen.waitForIdle()
        screen.onNodeWithText(checkNotNull(view.playing?.title)).performClick()
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun assertPlayed(vararg tasks: PlaybackTask) =
        assertEquals(tasks.map { "playback $it" }, link.calls.filter { it.startsWith("playback") })

    @Test
    fun `the player skips, pauses, shuffles and repeats`() {
        openPlayer(Scenes.music)
        for (name in listOf("Previous", "Pause", "Next", "Shuffle", "Repeat")) describedAs(name).performClick()
        tell(Scenes.music.run { copy(playing = playing?.copy(repeat = RepeatMode.ALL, shuffle = true)) })
        describedAs("Shuffle").assertIsOn()
        for (name in listOf("Repeat", "Shuffle")) describedAs(name).performClick()
        assertPlayed(
            PlaybackTask.Previous,
            PlaybackTask.Pause,
            PlaybackTask.Next,
            PlaybackTask.Shuffle(true),
            PlaybackTask.Repeat(RepeatMode.ALL),
            PlaybackTask.Repeat(RepeatMode.ONE),
            PlaybackTask.Shuffle(false)
        )
    }

    @Test
    fun `a station has nothing to skip, and no end`() {
        openPlayer(Scenes.station)
        screen.onNodeWithText("Radio North").assertIsDisplayed()
        for (name in listOf("Previous", "Next", "Shuffle", "Repeat", "Queue")) describedAs(name).assertDoesNotExist()
        describedAs("Pause").performClick()
        assertPlayed(PlaybackTask.Pause)
    }

    @Test
    fun `the queue is read on, and says what is missing or old`() {
        openPlayer(Scenes.music)
        describedAs("Queue").performClick()
        screen.waitForIdle()
        screen.onNodeWithText("8 of 20 titles read").assertIsDisplayed()
        assertEquals("asked once for this length", listOf("more queue"), link.calls)
        val longer = Scenes.music.run { copy(playing = playing?.copy(queue = (1..12).map(::queueItem))) }
        tell(longer)
        screen.onNode(hasScrollAction()).performScrollToNode(hasText("Read more titles"))
        screen.waitForIdle()
        assertEquals(listOf("more queue", "more queue"), link.calls)
        link.calls.clear()
        tell(longer.copy(playing = longer.playing?.copy(queueStale = true)))
        screen.onNodeWithText("The queue may be out of date.").assertIsDisplayed()
        screen.onNode(hasScrollAction()).performScrollToNode(hasText("Read again"))
        tap("Read again")
        assertEquals(listOf("more queue"), link.calls)
        tell(Scenes.music.run { copy(playing = playing?.copy(queueComplete = true)) })
        screen.onNodeWithText("Titles: 8").assertExists()
        screen.onNodeWithText("Read more titles").assertDoesNotExist()
    }

    @Test
    fun `the player closes with the music`() {
        openPlayer(Scenes.music)
        tell(Scenes.film)
        describedAs("Close the player").assertDoesNotExist()
        tell(Scenes.music)
        describedAs("Close the player").assertDoesNotExist()
        title(LIVING_ROOM).assertIsDisplayed()
    }

    @Test
    fun `any start page is arranged from the page More, a hidden one comes back`() {
        start(Scenes.film)
        screen.runOnIdle { home.hidePage() }
        turnTo("More")
        tap("Arrange the start page")
        screen.onNodeWithText("hidden").assertIsDisplayed()
        screen.onNodeWithText("Signal").assertDoesNotExist()
        tap("Cinema")
        screen.onNodeWithText("Arrange Cinema").assertIsDisplayed()
        tap("Done")
        assertEquals(PageId.Cinema, home.state.value.page.id)
    }

    @Test
    fun `the look is chosen and stays`() {
        start(Scenes.film)
        turnTo("More")
        tap("Appearance")
        for (choice in listOf("Dark", "From the wallpaper")) tap(choice)
        for (choice in listOf("Cinema", "Music", "To suit the source", "Last used")) {
            tapScrolled(choice)
            screen.onNodeWithText(choice).assertIsSelected()
        }
        for (switch in listOf("Colour from the cover", "Page follows the source")) tapScrolled(switch)
        tapScrolled("Language")
        assertEquals(listOf("language settings"), asked)
        val saved = SettingsStore(folder.root).home
        assertEquals(Brightness.Dark, saved.brightness)
        assertEquals(AccentSource.Wallpaper, saved.accent)
        assertEquals(OpeningPage.Last, saved.opening)
        assertFalse(saved.takesCoverColour || saved.followsSource)
    }

    @Test
    fun `receivers are reached from the page More, too`() {
        start(Scenes.film)
        turnTo("More")
        tap("Receivers")
        screen.onNodeWithText("Add receiver").assertIsDisplayed()
    }

    @Test
    fun `the project page and the source of UniFFI are linked`() {
        start(Scenes.film)
        turnTo("More")
        tap("About the app")
        tapScrolled("Project page")
        tapScrolled("UniFFI source code")
        assertEquals(
            listOf("https://github.com/Varitras/Denon-Control", "https://github.com/mozilla/uniffi-rs"),
            asked
        )
    }
}
