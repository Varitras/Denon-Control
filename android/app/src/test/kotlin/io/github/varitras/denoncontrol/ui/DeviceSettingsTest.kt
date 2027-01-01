package io.github.varitras.denoncontrol.ui

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.choiceSetting
import io.github.varitras.denoncontrol.receiver.switchSetting
import io.github.varitras.denoncontrol.receiver.withSettings
import io.github.varitras.denoncontrol.tiles.HomeSheet
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** What is set at the device itself, and for zone 2. */
@RunWith(RobolectricTestRunner::class)
class DeviceSettingsTest : AppScreen() {
    private val link = FakeReceiverLink(LIVING_ROOM)
    private val film = Scenes.film

    private fun tell(view: ReceiverView) {
        screen.runOnIdle { link.report(view) }
        screen.waitForIdle()
    }

    private fun start(view: ReceiverView) {
        show(link)
        tell(view)
        link.calls.clear()
    }

    private fun openMore() {
        screen.onNode(hasText("More") and isSelectable()).performClick()
        screen.waitForIdle()
    }

    private fun described(name: String) = screen.onNodeWithContentDescription(name)

    private fun tapDescribed(name: String) {
        described(name).performScrollTo().performClick()
        screen.waitForIdle()
    }

    private val heading get() = screen.onNode(hasText("Device") and isHeading())

    @Test
    fun `the display and the headphones are set at once, the HDMI output after a question`() {
        start(
            film.withSettings(
                switchSetting(SettingId.BLUETOOTH_TRANSMITTER, true),
                choiceSetting(
                    SettingId.BLUETOOTH_OUTPUT,
                    SettingOption.WithSpeakers,
                    SettingOption.WithSpeakers,
                    SettingOption.BluetoothOnly
                )
            )
        )
        openMore()
        tapDescribed("Display brightness, Dark")
        screen.onNodeWithText("Bluetooth headphones").performScrollTo().performClick()
        tapDescribed("Sound through, Headphones only")
        tapDescribed("HDMI output, 2")
        val asked = listOf("DIMMER Dark", "BLUETOOTH_TRANSMITTER false", "BLUETOOTH_OUTPUT BluetoothOnly")
        assertEquals(asked, link.calls)
        screen.onNodeWithText("The picture may be gone afterwards.").assertIsDisplayed()
        tap("Cancel")
        assertEquals(asked, link.calls)
        tapDescribed("HDMI output, 2")
        tap("Switch")
        assertEquals(asked + "HDMI_MONITOR Second", link.calls)
    }

    @Test
    fun `without the transmitter nothing chooses where its sound goes`() {
        start(film)
        openMore()
        described("Sound through, Headphones only").performScrollTo().assertIsNotEnabled()
        screen.onNodeWithText("Works only while the Bluetooth transmitter is on").assertExists()
    }

    @Test
    fun `off or out of reach the device is greyed and says why once`() {
        val off = film.copy(
            main = film.main.copy(power = false),
            settings = film.settings.map { it.copy(block = BlockReason.MAIN_ZONE_OFF) }
        )
        start(off)
        openMore()
        screen.onAllNodesWithText("Works only while the main zone is on").assertCountEquals(1)
        described("Display brightness, Dark").performScrollTo().assertIsNotEnabled()
        tell(film.copy(connection = Connection.Waiting(60_000u)))
        screen.onAllNodesWithText("Receiver not connected").assertCountEquals(1)
        described("HDMI output, 2").performScrollTo().assertIsNotEnabled()
        assertEquals(emptyList<String>(), link.calls)
    }

    @Test
    fun `a receiver that has none of it has no such section`() {
        start(film)
        openMore()
        heading.performScrollTo().assertIsDisplayed()
        tell(film.copy(settings = emptyList()))
        heading.assertDoesNotExist()
    }

    private fun openZone2() {
        screen.runOnIdle { home.openSheet(HomeSheet.Zone2) }
        screen.waitForIdle()
    }

    @Test
    fun `zone 2 has its own quick select and sleep timer`() {
        start(
            film.copy(
                zone2 = film.zone2?.copy(sleep = SleepView.Minutes(60u), quickSelect = 2u),
                quickSelects = Scenes.game.quickSelects
            )
        )
        openZone2()
        described("Quick select, Musik").assertIsSelected()
        tapDescribed("Quick select, Nacht")
        screen.onNode(hasText("Sleep timer") and hasText("60 min")).performScrollTo().performClick()
        screen.waitForIdle()
        screen.onNodeWithText("60 min").assertIsSelected()
        tap("120 min")
        assertEquals(listOf("quick select 4 in zone 2", "sleep 120 in zone 2"), link.calls)
    }

    @Test
    fun `a zone 2 that is off offers neither`() {
        start(film.copy(zone2 = film.zone2?.copy(power = false)))
        openZone2()
        screen.onNodeWithText("Sleep timer").assertDoesNotExist()
        screen.onNodeWithText("Quick select").assertDoesNotExist()
    }

    @Test
    fun `a quick select without a name of its own has its number`() {
        start(film.copy(quickSelects = film.quickSelects))
        openZone2()
        tapDescribed("Quick select, 3")
        assertEquals(listOf("quick select 3 in zone 2"), link.calls)
        tell(film.copy(quickSelects = emptyList()))
        described("Quick select, 3").assertDoesNotExist()
    }
}
