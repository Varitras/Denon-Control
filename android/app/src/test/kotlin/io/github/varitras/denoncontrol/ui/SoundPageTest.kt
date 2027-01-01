package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.audysseySettings
import io.github.varitras.denoncontrol.receiver.channel
import io.github.varitras.denoncontrol.receiver.choiceSetting
import io.github.varitras.denoncontrol.receiver.level
import io.github.varitras.denoncontrol.receiver.numberSetting
import io.github.varitras.denoncontrol.receiver.switchSetting
import io.github.varitras.denoncontrol.receiver.withSettings
import io.github.varitras.denoncontrol.receiver.withoutSetting
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val MODE = "Mode"
private const val LEVELS = "Levels"
private const val ROOM = "Room"

@RunWith(RobolectricTestRunner::class)
class SoundPageTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun start(view: ReceiverView, tab: String = MODE) {
        show(link)
        tell(view)
        turnTo("Sound")
        turnTo(tab)
        link.calls.clear()
    }

    private fun turnTo(name: String) {
        screen.onNode(hasText(name) and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private fun describedAs(name: String) = screen.onNodeWithContentDescription(name)

    private fun tapDescribed(name: String) {
        describedAs(name).performScrollTo().performClick()
        screen.waitForIdle()
    }

    private fun tapScrolled(text: String) {
        screen.onNodeWithText(text).performScrollTo().performClick()
        screen.waitForIdle()
    }

    private fun slider(name: String) = screen.onNode(
        hasContentDescription(name) and SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress)
    )

    private fun slide(name: String, value: Float) {
        slider(name).performScrollTo().performSemanticsAction(SemanticsActions.SetProgress) { it(value) }
        screen.waitForIdle()
    }

    private fun says(text: String) = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, text)

    private fun count(text: String) = screen.onAllNodesWithText(text).fetchSemanticsNodes().size

    private val noDirac = BlockReason.MULT_EQ_ON

    /** A calibrated receiver with Audyssey. */
    private val audyssey = Scenes.television.run {
        copy(
            sound = sound.copy(room = RoomCorrection.Audyssey("AUDYSSEY", calibrated = true)),
            settings = audysseySettings() + switchSetting(SettingId.GRAPHIC_EQ, false, noDirac)
        )
    }

    @Test
    fun `the tab chosen stays while other pages are shown`() {
        start(Scenes.film, ROOM)
        turnTo("Start")
        turnTo("Sound")
        screen.onNode(hasText(ROOM) and isSelectable()).assertIsSelected()
        screen.onNodeWithText("Dirac Live").assertIsDisplayed()
        tell(Scenes.film.run { copy(main = main.copy(power = false)) })
        tell(Scenes.film)
        screen.onNode(hasText(ROOM) and isSelectable()).assertIsSelected()
    }

    @Test
    fun `every control of the sound mode asks the receiver for its own value`() {
        start(Scenes.film)
        tap("Pure")
        tap("Dolby Atmos")
        tap("Stereo")
        tapDescribed("Dialogue Enhancer, High")
        tapDescribed("Dynamic compression, Low")
        tapScrolled("Cinema EQ")
        tapScrolled("Loudness management")
        slide("Audio delay", 127f)
        tapDescribed("IMAX high-pass, 120 Hz")
        slide("Effect level", 3.4f)
        tapScrolled("Center Spread")
        val expected = listOf(
            "category PURE",
            "mode MUSIC Stereo",
            "DIALOGUE_ENHANCER High",
            "DYNAMIC_COMPRESSION Low",
            "CINEMA_EQ true",
            "LOUDNESS_MANAGEMENT false",
            "AUDIO_DELAY 130",
            "IMAX_HIGH_PASS 120 Hz",
            "EFFECT_LEVEL 3",
            "CENTER_SPREAD true"
        )
        assertEquals(expected, link.calls)
    }

    @Test
    fun `every level asks the receiver for its own value`() {
        start(Scenes.film, LEVELS)
        for ((name, value) in listOf("Bass" to 3f, "Treble" to -2f, "Subwoofer 1" to 1.4f, "Subwoofer 2" to -6f)) {
            slide(name, value)
        }
        tapScrolled("Tone control")
        val expected = listOf(
            "${LevelControl.Bass} 3.0",
            "${LevelControl.Treble} -2.0",
            "${LevelControl.Subwoofer(1u)} 1.5",
            "${LevelControl.Subwoofer(2u)} -6.0",
            "tone control false"
        )
        assertEquals(expected, link.calls)
    }

    @Test
    fun `Audyssey is set value by value, the reference level only with Dynamic EQ`() {
        start(audyssey, ROOM)
        screen.onNode(hasText("Audyssey") and isHeading()).assertIsDisplayed()
        tapDescribed("MultEQ, Flat")
        tapDescribed("Reference level offset, 10 dB")
        tapDescribed("Dynamic Volume, Heavy")
        tapScrolled("Dynamic EQ")
        val expected = listOf(
            "MULT_EQ Flat",
            "REFERENCE_LEVEL 10 dB",
            "DYNAMIC_VOLUME Heavy",
            "DYNAMIC_EQ false"
        )
        assertEquals(expected, link.calls)
        tell(audyssey.copy(settings = audysseySettings(isDynamicEqOn = false)))
        describedAs("Reference level offset, 10 dB").assertIsNotEnabled()
        screen.onNodeWithText("Works only while Dynamic EQ is on").assertExists()
    }

    @Test
    fun `the speaker preset is loaded only after a question`() {
        start(Scenes.film, ROOM)
        tap("Whole room")
        tapDescribed("Speaker preset, 1")
        screen.onNodeWithText("Load the other speaker preset?").assertDoesNotExist()
        tapDescribed("Speaker preset, 2")
        assertEquals(listOf("dirac 2"), link.calls)
        tap("Cancel")
        assertEquals(listOf("dirac 2"), link.calls)
        tapDescribed("Speaker preset, 2")
        tap("Load")
        assertEquals(listOf("dirac 2", "SPEAKER_PRESET Second"), link.calls)
        screen.onNodeWithText("Load the other speaker preset?").assertDoesNotExist()
    }

    @Test
    fun `a question whose setting is locked meanwhile goes away`() {
        start(Scenes.film, ROOM)
        tapDescribed("Speaker preset, 2")
        val preset = Scenes.film.settings.single { it.id == SettingId.SPEAKER_PRESET }
        tell(Scenes.film.withSettings(preset.copy(block = BlockReason.NOT_READ_YET)))
        screen.onNodeWithText("Load").assertDoesNotExist()
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a level let go shows what was asked for until the receiver tells its own`() {
        start(Scenes.film, LEVELS)
        slide("Bass", 5f)
        screen.mainClock.advanceTimeBy(1_000)
        slider("Bass").assert(says("+5 dB"))
        screen.mainClock.advanceTimeBy(3_000)
        slider("Bass").assert(says("+2 dB"))
        slide("Bass", 5f)
        tell(Scenes.film.run { copy(sound = sound.copy(bass = level(4f))) })
        screen.mainClock.advanceTimeBy(4_000)
        slider("Bass").assert(says("+4 dB"))
    }

    private fun delayOf(milliseconds: Int, block: BlockReason? = null) =
        numberSetting(SettingId.AUDIO_DELAY, milliseconds, 0..500, SettingUnit.MILLISECONDS, block)

    @Test
    fun `a slow answer keeps the value asked for, a refusal brings back the old one`() {
        val answers = mutableListOf<CompletableDeferred<CommandOutcome>>()
        link.settingAnswers = answers
        start(Scenes.film)
        slide("Audio delay", 100f)
        screen.mainClock.advanceTimeBy(10_000)
        slider("Audio delay").assert(says("100 ms"))
        screen.runOnIdle { answers.single().complete(CommandOutcome.NotConfirmed) }
        screen.waitForIdle()
        slider("Audio delay").assert(says("43 ms"))
        screen.onNodeWithText("The receiver did not confirm.").assertIsDisplayed()
    }

    @Test
    fun `single milliseconds count from the last one asked for`() {
        link.settingAnswers = mutableListOf()
        start(Scenes.film)
        repeat(3) { tapDescribed("Raise Audio delay") }
        tapDescribed("Lower Audio delay")
        assertEquals(listOf(44, 45, 46, 45).map { "AUDIO_DELAY $it" }, link.calls)
        slider("Audio delay").assert(says("45 ms"))
        tell(Scenes.film.withSettings(delayOf(500)))
        screen.runOnIdle { link.settingAnswers?.last()?.complete(CommandOutcome.Confirmed) }
        screen.waitForIdle()
        screen.mainClock.advanceTimeBy(4_000)
        describedAs("Raise Audio delay").assertIsNotEnabled()
        describedAs("Lower Audio delay").assertIsEnabled()
    }

    /** Else the value asked for first would stay although the finger took it back. */
    @Test
    fun `back to the old value is sent while another one is on its way`() {
        link.settingAnswers = mutableListOf()
        start(Scenes.film.withSettings(delayOf(40)))
        slide("Audio delay", 100f)
        slide("Audio delay", 40f)
        assertEquals(listOf("AUDIO_DELAY 100", "AUDIO_DELAY 40"), link.calls)
    }

    @Test
    fun `what the value in use asks for is not sent again`() {
        start(Scenes.film)
        tapDescribed("Dialogue Enhancer, Low")
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a value that cannot be chosen here is named beside the setting`() {
        start(
            audyssey.withSettings(
                choiceSetting(SettingId.MULT_EQ, SettingOption.Manual, SettingOption.Flat, SettingOption.Off)
            ),
            ROOM
        )
        screen.onNodeWithText("Manual").assertIsDisplayed()
        tapDescribed("MultEQ, Off")
        assertEquals(listOf("MULT_EQ Off"), link.calls)
    }

    @Test
    fun `what cannot be changed now is greyed, with the reason`() {
        start(Scenes.television)
        screen.onNodeWithText("Dialogue Enhancer").assertDoesNotExist()
        describedAs("Dynamic compression, High").performScrollTo().assertIsNotEnabled()
        screen.onNodeWithText("Cinema EQ").assertIsNotEnabled()
        assertEquals(3, screen.onAllNodes(hasText("The receiver does not offer this now.")).fetchSemanticsNodes().size)
        turnTo(LEVELS)
        for (name in listOf("Bass", "Treble")) slider(name).assertIsNotEnabled()
        assertEquals(2, count("Works only while the tone control is on"))
        slider("Subwoofer").assertIsEnabled()
        turnTo(ROOM)
        describedAs("MultEQ, Flat").assertIsNotEnabled()
        screen.onNodeWithText("Dynamic EQ").assertIsNotEnabled()
        tell(Scenes.film)
        screen.onNodeWithText("Dirac 3: empty").assertIsNotEnabled()
    }

    @Test
    fun `a reason all rows share is said once`() {
        start(Scenes.television, ROOM)
        assertEquals(1, count("Audyssey is not calibrated."))
        tell(Scenes.film)
        turnTo(LEVELS)
        assertEquals(1, count("The receiver does not take this while Dirac is on."))
        describedAs("Raise Center").assertIsNotEnabled()
    }

    @Test
    fun `of the details of a sound mode only those that can be changed now are shown`() {
        start(Scenes.film)
        screen.onNodeWithText("For this sound mode").performScrollTo().assertIsDisplayed()
        screen.onNodeWithText("Restorer").assertDoesNotExist()
        screen.onNodeWithText("Headphone EQ").assertDoesNotExist()
        tell(Scenes.television)
        screen.onNodeWithText("For this sound mode").assertDoesNotExist()
    }

    @Test
    fun `the details of a sound mode stay greyed while the connection comes back`() {
        start(Scenes.film)
        val ofThisMode = setOf(SettingId.IMAX_HIGH_PASS, SettingId.RESTORER)
        fun everyOne(block: BlockReason) = Scenes.film.settings.map { setting ->
            setting.copy(block = block, isOffered = null.takeIf { setting.id in ofThisMode } ?: setting.isOffered)
        }
        val offered = Scenes.film.settings.filter { it.isOffered == true }.map { it.id }
        assertTrue("$offered", SettingId.IMAX_HIGH_PASS in offered && SettingId.RESTORER !in offered)
        val away = Scenes.film.copy(connection = Connection.Connecting, model = null)
        for (now in listOf(
            away.copy(settings = everyOne(BlockReason.OFFLINE)),
            Scenes.film.copy(connection = Connection.Reading, settings = everyOne(BlockReason.OFFLINE)),
            Scenes.film.copy(settings = everyOne(BlockReason.NOT_READ_YET), everythingRead = false)
        )) {
            tell(now)
            screen.onNodeWithText("For this sound mode").performScrollTo().assertIsDisplayed()
            describedAs("IMAX high-pass, 120 Hz").performScrollTo().assertIsNotEnabled()
            screen.onNodeWithText("Restorer").assertDoesNotExist()
            assertEquals("the value is known", 0, count("–"))
        }
        tell(Scenes.film)
        describedAs("IMAX high-pass, 120 Hz").performScrollTo().assertIsEnabled()
    }

    @Test
    fun `a value that is still to come is a dash and not called missing`() {
        val toCome = BlockReason.NOT_READ_YET
        fun withBlock(block: BlockReason) = Scenes.film.run {
            copy(sound = sound.copy(toneControl = null, bass = level(null, block), treble = level(null, block)))
        }.withSettings(
            switchSetting(SettingId.CINEMA_EQ, null, toCome),
            choiceSetting(SettingId.DYNAMIC_COMPRESSION, null, SettingOption.Off, SettingOption.High, block = toCome),
            delayOf(0).copy(block = toCome)
        )
        start(withBlock(toCome), LEVELS)
        screen.onAllNodesWithText("The receiver does not offer this.").assertCountEquals(0)
        val levelsOfSpeakers = Scenes.film.sound.channels.size
        screen.onAllNodesWithText("–").assertCountEquals(3 + levelsOfSpeakers)
        turnTo(MODE)
        screen.onNode(hasText("Cinema EQ") and hasText("–")).assertIsNotEnabled()
        describedAs("Dynamic compression, High").assertIsNotEnabled()
        turnTo(LEVELS)
        tell(withBlock(BlockReason.NOT_OFFERED))
        screen.onAllNodesWithText("The receiver does not offer this.").assertCountEquals(3)
    }

    @Test
    fun `speakers take steps only, and a level is unknown until told`() {
        start(Scenes.television, LEVELS)
        slider("Center").assertDoesNotExist()
        val note = screen.onNodeWithText("The receiver tells a level only after a change.")
        note.performScrollTo().assertIsDisplayed()
        tapDescribed("Raise Center")
        tapDescribed("Lower Front left")
        assertEquals(listOf("level of C up", "level of FL down"), link.calls)
        val told = listOf(channel("FL", 6f), channel("C", 0f))
        tell(Scenes.television.run { copy(sound = sound.copy(channels = told)) })
        note.assertDoesNotExist()
        screen.onNodeWithText("+6.0 dB").assertExists()
        describedAs("Raise Front left").assertIsNotEnabled()
        describedAs("Lower Front left").assertIsEnabled()
        screen.onNodeWithText("Front right").assertDoesNotExist()
    }

    @Test
    fun `a receiver without a setting has no row for it`() {
        start(Scenes.film.withoutSetting(SettingId.SPEAKER_PRESET), ROOM)
        screen.onNodeWithText("Speaker preset").assertDoesNotExist()
        screen.onNodeWithText("MultEQ").assertDoesNotExist()
        turnTo(MODE)
        screen.onNodeWithText("Cinema EQ").performScrollTo()
        tapScrolled("Loudness management")
        screen.onNodeWithText("Loudness management").assertIsOn()
        assertTrue(link.calls.isNotEmpty())
    }
}
