package io.github.varitras.denoncontrol.quickcontrols

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import io.github.varitras.denoncontrol.ui.Phone
import io.github.varitras.denoncontrol.ui.VolumeActions
import io.github.varitras.denoncontrol.ui.slideTo
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class QuickControlsTest {
    @get:Rule
    val screen = createComposeRule()

    private val asked = mutableListOf<String>()
    private val actions = QuickActions(
        VolumeActions({}, {}, {}, { asked += "volume $it" }, { asked += "muted $it" }),
        selectSource = { asked += it },
        openApp = { asked += "app" },
        close = { asked += "close" }
    )
    private val film = AppState(
        VolumeState(minimum = -80f, decibels = -34.5f, isMuted = false, canSet = true),
        ConnectionState.Connected,
        receiver = "Living room",
        view = Scenes.film,
        told = Scenes.film
    )
    private var state by mutableStateOf(film)

    private fun show(fontScale: Float = 1f) = screen.setContent {
        Phone(fontScale, Locale.ENGLISH, isDark = true) { QuickControls(state, emptyList(), actions) }
    }

    /** The one to choose, not the heading of the same name. */
    private fun source(name: String) = screen.onNode((hasContentDescription(name) or hasText(name)) and isSelectable())

    @Test
    fun `it shows what plays and takes volume, mute and source`() {
        show()
        screen.onNodeWithText("Dolby Atmos · 7.1 → 7.1.4 · 4K24 HDR10 · Living room").assertExists()
        screen.onNodeWithContentDescription("Volume").slideTo(-40f)
        source("Media Player").assertIsSelected()
        source("TV Audio").performClick()
        assertEquals(listOf("volume -40.0", "TV"), asked)
    }

    @Test
    fun `in standby nothing can be moved or switched on`() {
        state = film.copy(
            volume = film.volume.copy(canSet = false),
            told = Scenes.film.run { copy(main = main.copy(power = false)) }
        )
        show()
        screen.onNodeWithText("Standby").assertExists()
        source("TV Audio").assertIsNotEnabled()
        screen.onNodeWithContentDescription("Volume").assertIsNotEnabled()
    }

    @Test
    fun `old sources cannot be chosen while the receiver is not there`() {
        state = film.copy(connection = ConnectionState.Connecting, told = null)
        show()
        source("TV Audio").assertIsNotEnabled()
        source("Media Player").assertIsNotSelected()
        screen.onNodeWithText("−34.5 dB", substring = true).assertDoesNotExist()
    }

    @Test
    fun `a source can be chosen as soon as the receiver says that it is on`() {
        state = film.copy(connection = ConnectionState.Reading, told = Scenes.nothing)
        show()
        source("TV Audio").performClick()
        assertEquals(listOf("TV"), asked)
    }

    @Test
    fun `a tap beside it closes, one on it does not`() {
        show()
        screen.onNodeWithText("Dolby Atmos", substring = true).performTouchInput { click() }
        assertEquals(emptyList<String>(), asked)
        screen.onRoot().performTouchInput { click(Offset(centerX, 20f)) }
        assertEquals(listOf("close"), asked)
    }

    @Test
    fun `everything can be reached in large type`() {
        show(fontScale = 2f)
        screen.onNodeWithText("Open the app").performScrollTo().performClick()
        assertEquals(listOf("app"), asked)
    }
}
