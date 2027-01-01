package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.EqualizerView
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.equalizer
import io.github.varitras.denoncontrol.receiver.switchSetting
import io.github.varitras.denoncontrol.receiver.withSettings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class EqualizerPageTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun with(equalizer: EqualizerView, isOn: Boolean = true) =
        Scenes.film.copy(equalizer = equalizer).withSettings(switchSetting(SettingId.GRAPHIC_EQ, isOn))

    private fun start(view: ReceiverView) {
        show(link)
        tell(view)
        turnTo("Sound")
        turnTo("Room")
        screen.onNodeWithText("Graphic EQ").performScrollTo().performClick()
        screen.waitForIdle()
        link.calls.clear()
    }

    private fun turnTo(name: String) {
        screen.onNode(hasText(name) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private fun band(hertz: Int) = screen.onNodeWithContentDescription("$hertz Hz")

    private fun says(text: String) = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, text)

    private fun tapScrolled(text: String) {
        screen.onNodeWithText(text).performScrollTo().performClick()
        screen.waitForIdle()
    }

    @Test
    fun `the curves are read only while the page is open`() {
        start(with(equalizer()))
        assertTrue(link.showsEqualizer)
        goBack()
        assertFalse(link.showsEqualizer)
        screen.onNode(hasText("Room") and isSelectable()).assertIsSelected()
        tapScrolled("Graphic EQ")
        assertTrue(link.showsEqualizer)
        turnTo("Library")
        assertFalse(link.showsEqualizer)
    }

    @Test
    fun `a band is sent once, when the finger lets go`() {
        start(with(equalizer()))
        band(1_000).performScrollTo().performTouchInput {
            down(center)
            repeat(5) { moveBy(Offset(0f, height / 20f)) }
        }
        screen.waitForIdle()
        assertEquals(emptyList<String>(), link.calls)
        band(1_000).performTouchInput { up() }
        screen.waitForIdle()
        val sent = Regex("band 4 of all to (-?\\d+), reading 7").matchEntire(link.calls.single())
        val tenths = checkNotNull(sent) { "${link.calls}" }.groupValues[1].toInt()
        assertTrue("$tenths", tenths in -160..-110 && tenths % 5 == 0)
    }

    @Test
    fun `a screen reader sets a band in steps of half a decibel`() {
        start(with(equalizer(List(9) { 40 })))
        band(63).performScrollTo().assert(says("+4 dB"))
        band(63).performSemanticsAction(SemanticsActions.SetProgress) { it(-23f) }
        screen.waitForIdle()
        assertEquals(listOf("band 0 of all to -25, reading 7"), link.calls)
        band(63).assert(says("−2.5 dB"))
    }

    @Test
    fun `a tap on the band sets it, above the top is no more than the most`() {
        start(with(equalizer()))
        band(16_000).performScrollTo().performTouchInput { click(Offset(centerX, 1f)) }
        screen.waitForIdle()
        assertEquals(listOf("band 8 of all to 60, reading 7"), link.calls)
    }

    @Test
    fun `a move begun for other curves is dropped`() {
        start(with(equalizer()))
        band(500).performScrollTo().performTouchInput {
            down(center)
            repeat(5) { moveBy(Offset(0f, height / 20f)) }
        }
        tell(with(equalizer(List(9) { 10 }, reading = 8u)))
        band(500).assert(says("+1 dB"))
        band(500).performTouchInput { up() }
        screen.waitForIdle()
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a move that something else takes over sends nothing`() {
        start(with(equalizer(List(9) { 40 })))
        fun moveAndLose() {
            band(500).performScrollTo().performTouchInput {
                down(center)
                repeat(5) { moveBy(Offset(0f, height / 20f)) }
                cancel()
            }
            screen.waitForIdle()
        }
        moveAndLose()
        band(500).assert(says("+4 dB"))
        assertEquals(emptyList<String>(), link.calls)
        band(500).performSemanticsAction(SemanticsActions.SetProgress) { it(10f) }
        screen.waitForIdle()
        moveAndLose()
        assertEquals("the change before stays", listOf("band 3 of all to 10, reading 7"), link.calls)
        band(500).assert(says("+1 dB"))
    }

    @Test
    fun `while curves are read again the page says so`() {
        start(with(equalizer(List(9) { 40 }, state = CurvesState.READING)))
        screen.onNodeWithText("Reading…").performScrollTo().assertIsDisplayed()
        band(500).performScrollTo().assertIsNotEnabled()
        tell(with(equalizer(List(9) { 40 }, block = BlockReason.NOT_READ_YET)))
        screen.onNodeWithText("Reading…").assertExists()
        tell(with(equalizer(List(9) { 40 })))
        screen.onNodeWithText("Reading…").assertDoesNotExist()
        band(500).assertIsEnabled()
    }

    @Test
    fun `pairs and single speakers have curves of their own`() {
        val bands = listOf(0, 40, 0, -125, 0, 0, 30, 60, 0)
        start(with(equalizer(bands)))
        screen.onNode(hasText("different curves", substring = true)).performScrollTo().assertIsDisplayed()
        tapScrolled("Pairs")
        screen.onNodeWithText("Front").assertIsSelected()
        band(500).performScrollTo().assert(says("−12.5 dB"))
        tapScrolled("Surround")
        band(500).assert(says("0 dB"))
        tapScrolled("Single")
        tapScrolled("Top front right")
        band(125).performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(10f) }
        screen.waitForIdle()
        assertEquals(listOf("band 1 of TFR to 10, reading 7"), link.calls)
    }

    @Test
    fun `all bands go to zero only after a question`() {
        start(with(equalizer(listOf(0, 40, 0, 0, 0, 0, 0, 0, 0))))
        tapScrolled("Pairs")
        tapScrolled("All to 0")
        tap("Cancel")
        assertEquals(emptyList<String>(), link.calls)
        tapScrolled("All to 0")
        tap("Set to 0")
        assertEquals(listOf("flatten pair FRO, reading 7"), link.calls)
        tell(with(equalizer()))
        screen.onNodeWithText("All to 0").assertIsNotEnabled()
    }

    @Test
    fun `locked, the page can still be read`() {
        start(Scenes.film)
        screen.onNode(hasText("Works only while Dirac is off") and hasText("Graphic EQ")).assertIsNotEnabled()
        tapScrolled("Pairs")
        band(125).performScrollTo().assertIsNotEnabled().assert(says("+4 dB"))
        band(125).performTouchInput { click() }
        screen.onNodeWithText("All to 0").assertIsNotEnabled()
        assertEquals(emptyList<String>(), link.calls)
        tell(Scenes.television)
        screen.onNodeWithText("Works only while MultEQ is off").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun `the row that leads there says why it is locked, else whether it is on`() {
        show(link)
        tell(Scenes.film)
        turnTo("Sound")
        turnTo("Room")
        val row = { detail: String -> screen.onNode(hasText("Graphic EQ") and hasText(detail)) }
        row("Works only while Dirac is off").performScrollTo().assertIsEnabled()
        tell(with(equalizer(), isOn = false))
        row("Off").assertIsDisplayed()
        tell(with(equalizer()))
        row("On").assertIsDisplayed()
        tell(with(equalizer(block = BlockReason.NOT_READ_YET)))
        row("On").assertIsDisplayed()
    }

    @Test
    fun `curves that could not be read are read again on a tap`() {
        start(with(equalizer(state = CurvesState.FAILED)))
        band(125).performScrollTo().assertIsNotEnabled()
        tapScrolled("Read again")
        assertEquals(listOf("read the curves again"), link.calls)
        tell(with(equalizer(state = CurvesState.READING).copy(curves = emptyList())))
        screen.onNodeWithText("Reading…").assertIsDisplayed()
        screen.onNodeWithText("Read again").assertDoesNotExist()
    }

    @Test
    fun `switched off it says that the curves do nothing`() {
        start(with(equalizer(), isOn = false))
        val note = screen.onNodeWithText("Switched off, the curves have no effect.")
        note.assertIsDisplayed()
        screen.onNode(hasText("Graphic EQ") and isToggleable()).performClick()
        screen.waitForIdle()
        assertEquals(listOf("GRAPHIC_EQ true"), link.calls)
        tell(with(equalizer()))
        note.assertDoesNotExist()
    }

    @Test
    fun `standby closes the page, a lost connection greys it`() {
        start(with(equalizer(block = null)))
        tell(with(equalizer(block = BlockReason.OFFLINE)).copy(connection = Connection.Waiting(60_000u)))
        screen.onNode(hasText("Graphic EQ") and isHeading()).assertIsDisplayed()
        band(125).performScrollTo().assertIsNotEnabled()
        tell(Scenes.film.run { copy(main = main.copy(power = false)) })
        screen.onNodeWithText("Standby").assertIsDisplayed()
        assertFalse(link.showsEqualizer)
        goBack()
        screen.onNode(hasText("Start") and isSelectable()).assertIsSelected()
    }
}
