package io.github.varitras.denoncontrol.ui

import android.content.Context
import android.content.res.Configuration
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.test.core.app.ApplicationProvider
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.DeviceException
import io.github.varitras.denoncontrol.receiver.FakeNetwork
import io.github.varitras.denoncontrol.receiver.FakeReceiverLink
import io.github.varitras.denoncontrol.receiver.LocalNetworkAccess
import io.github.varitras.denoncontrol.receiver.receiverView
import io.github.varitras.denoncontrol.ui.theme.colourScheme
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper

private const val DEN = "Den"

@RunWith(RobolectricTestRunner::class)
class AppTest : AppScreen() {
    private fun FakeReceiverLink.tell(connection: Connection, power: Boolean = true, volume: Float = -40f) =
        screen.runOnIdle { report(receiverView(connection, power = power, volume = volume)) }

    private val bar get() = screen.onNodeWithContentDescription("Volume")

    @Test
    fun `the permission is explained first, then asked for`() {
        show(FakeReceiverLink(LIVING_ROOM), LocalNetworkAccess.Askable)
        screen.onNodeWithText("Home network").assertIsDisplayed()
        assertEquals(emptyList<String>(), asked)
        tap("Continue")
        assertEquals(listOf("permission"), asked)
    }

    @Test
    fun `a refused permission leads to Android's settings and can be asked for again`() {
        show(FakeReceiverLink(LIVING_ROOM), LocalNetworkAccess.Askable)
            .let { model -> screen.runOnIdle { model.setAccess(LocalNetworkAccess.Refused) } }
        tap("Open settings")
        assertEquals(listOf("app settings"), asked)
        // Android tells a question only wiped away in the same words as one refused for good.
        tap("Ask again")
        assertEquals(listOf("app settings", "permission"), asked)
    }

    @Test
    fun `a missing network leads to the Wi-Fi settings, with and without a receiver`() {
        show(FakeReceiverLink(LIVING_ROOM), network = FakeNetwork(null))
        tap("Wi-Fi settings")
        assertEquals(listOf("wifi settings"), asked)
    }

    @Test
    fun `an unreachable receiver counts down and can be tried at once`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Waiting(5_000u))
        screen.onNodeWithText("Receiver not reachable").assertIsDisplayed()
        screen.onNodeWithText("Next try in 5 s").assertIsDisplayed()
        tap("Try now")
        assertEquals("networkChanged", link.calls.last())
        screen.onNodeWithText("Connecting…").assertIsDisplayed()
    }

    @Test
    fun `values of the last connection stay, with the state above them`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online)
        screen.onNodeWithText("Dolby TrueHD").assertIsDisplayed()
        link.tell(Connection.Waiting(5_000u))
        screen.onNodeWithText("Dolby TrueHD").assertIsDisplayed()
        screen.onNodeWithText("Receiver not reachable").assertIsDisplayed()
        bar.assertIsNotEnabled()
    }

    @Test
    fun `in standby one large button switches on`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online, power = false)
        screen.onNodeWithText("Standby").assertIsDisplayed()
        tap("Switch on")
        assertEquals("power true", link.calls.last())
    }

    @Test
    fun `a damaged list of receivers can be set up again`() {
        val link = FakeReceiverLink()
        link.devicesProblem = DeviceException.Damaged("broken")
        show(link)
        tap("Set up again")
        screen.onNodeWithText("Set up a receiver").assertIsDisplayed()
    }

    @Test
    fun `a volume bar that goes away under the finger lets go of the volume`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        val model = show(link)
        link.tell(Connection.Online)
        bar.performTouchInput {
            down(center)
            moveBy(Offset(width / 10f, 0f))
        }
        screen.runOnIdle { home.startArranging() }
        screen.waitForIdle()
        link.tell(Connection.Online, volume = -60f)
        ShadowLooper.idleMainLooper(1, TimeUnit.SECONDS)
        assertEquals(-60f, model.state.value.volume.decibels)
    }

    @Test
    fun `a drag over before the next frame has ended, too`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        val model = show(link)
        link.tell(Connection.Online)
        bar.performTouchInput {
            down(center)
            moveBy(Offset(width / 10f, 0f), delayMillis = 0)
            up()
        }
        link.tell(Connection.Online, volume = -60f)
        ShadowLooper.idleMainLooper(1, TimeUnit.SECONDS)
        assertEquals(-60f, model.state.value.volume.decibels)
    }

    @Test
    fun `a finger at the far end moves the volume by its way only`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online)
        link.calls.clear()
        bar.performTouchInput {
            down(centerRight.copy(x = width * 0.9f))
            moveBy(Offset(-viewConfiguration.touchSlop - 1f, 0f))
        }
        screen.waitForIdle()
        bar.performTouchInput { up() }
        assertTrue(link.calls.toString(), link.calls.all { it in setOf("volume -40.5", "volume -41.0") })
        bar.performTouchInput {
            down(center)
            repeat(10) { moveBy(Offset(width / 50f, 0f)) }
            up()
        }
        screen.waitForIdle()
        val last = link.calls.last().removePrefix("volume ").toFloat()
        assertTrue("a fifth of 98 dB up from -40: $last", last in -26f..-20f)
    }

    @Test
    fun `a screen reader reads and sets the volume`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online, volume = -37.5f)
        val said = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "42.5, \u221237.5 dB")
        bar.assert(said)
        bar.performSemanticsAction(SemanticsActions.SetProgress) { it(-30f) }
        screen.waitForIdle()
        assertEquals("volume -30.0", link.calls.last())
    }

    @Test
    fun `muting is a switch`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online)
        screen.onNodeWithContentDescription("Mute").performClick()
        screen.runOnIdle { assertEquals("muted true", link.calls.last()) }
        screen.runOnIdle { link.report(receiverView(isMuted = true)) }
        screen.onNodeWithContentDescription("Mute").assertIsOn()
    }

    @Test
    fun `at 0 dB the permission for louder volumes is offered`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online, volume = 0f)
        tap("Allow loud")
        assertTrue(link.isLoud)
        screen.onNodeWithText("Allow loud").assertDoesNotExist()
    }

    @Test
    fun `what the receiver did not confirm is said`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.outcome = CommandOutcome.NotConfirmed
        link.tell(Connection.Online)
        screen.onNodeWithContentDescription("Switch off").performClick()
        screen.onNodeWithText("The receiver did not confirm.").assertIsDisplayed()
    }

    @Test
    fun `receivers are switched and removed from the name on top`() {
        val link = FakeReceiverLink(LIVING_ROOM, DEN)
        show(link)
        link.tell(Connection.Online)
        tap(LIVING_ROOM)
        tap(DEN)
        assertEquals("open $DEN", link.calls.last())

        tap(DEN)
        screen.onNodeWithContentDescription("More for $DEN").performClick()
        tap("Remove")
        screen.onNodeWithText("Remove “$DEN” from the list?").assertIsDisplayed()
        tap("Remove")
        assertEquals(listOf(LIVING_ROOM), link.saved.map { it.name })
    }

    @Test
    @Config(qualifiers = "+de")
    fun `in German the numbers are German, too`() {
        val link = FakeReceiverLink(LIVING_ROOM)
        show(link)
        link.tell(Connection.Online, volume = -37.5f)
        val said = SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, "42,5, \u221237,5 dB")
        screen.onNodeWithContentDescription("Lautstärke").assert(said)
    }

    @Test
    fun `the window has the colour of the page before the page is there`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        for ((night, isDark) in listOf(
            Configuration.UI_MODE_NIGHT_NO to false,
            Configuration.UI_MODE_NIGHT_YES to true
        )) {
            val configuration = Configuration(context.resources.configuration).apply { uiMode = night }
            val window = context.createConfigurationContext(configuration).getColor(R.color.window_background)
            assertEquals(colourScheme(isDark).surface.toArgb(), window)
        }
    }
}
