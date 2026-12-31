package io.github.varitras.denoncontrol.widget

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import io.github.varitras.denoncontrol.R
import io.github.varitras.denoncontrol.core.ReceiverView
import io.github.varitras.denoncontrol.receiver.AppState
import io.github.varitras.denoncontrol.receiver.ConnectionState
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.Overview
import io.github.varitras.denoncontrol.receiver.Scenes
import io.github.varitras.denoncontrol.receiver.VolumeState
import java.util.TimeZone
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** Thursday, 31 December 2026, 21:05 in UTC. Android writes a narrow space before PM. */
private const val EVENING = 1_798_751_100_000L
private const val HOUR = 3_600_000L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class ReceiverWidgetTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val zone = TimeZone.getDefault()

    @Before
    fun setTimeZone() = TimeZone.setDefault(TimeZone.getTimeZone("UTC"))

    @After
    fun resetTimeZone() = TimeZone.setDefault(zone)

    private fun state(view: ReceiverView? = Scenes.film, connection: ConnectionState = ConnectionState.Connected) =
        AppState(
            VolumeState(minimum = -80f, decibels = view?.main?.volume, canSet = connection.isUp),
            connection,
            receiver = "Living room",
            view = view,
            valuesAt = EVENING - HOUR,
            isWanted = true
        )

    private fun content(state: AppState) = WidgetContent.of(Overview.of(state, now = EVENING), context)

    private fun off(view: ReceiverView) = view.copy(main = view.main.copy(power = false))

    @Test
    fun `a connected receiver is shown with the time of now`() {
        val content = content(state())
        assertEquals("Living room", content.name)
        assertEquals("9:05\u202fPM", content.status)
        assertEquals("Media Player · 9:05\u202fPM", content.brief)
        assertEquals("40.0", content.volume)
        assertEquals(Order.SwitchOff, content.power)
        assertEquals(Order.Mute, content.mute)
        assertTrue(content.takesVolume)
    }

    @Test
    fun `values of before name their day and time and what is going on`() {
        val gone = state(connection = ConnectionState.Connecting).copy(isWanted = false)
        assertEquals("Thu 8:05\u202fPM", content(gone).status)
        assertEquals("Updating… · Thu 8:05\u202fPM", content(gone.copy(isWanted = true)).status)
        val silent = gone.copy(isUnreachable = true)
        assertEquals("Not reachable · Thu 8:05\u202fPM", content(silent).status)
        assertEquals("Not reachable · Thu 8:05\u202fPM", content(silent).brief)
        val withoutWifi = state(connection = ConnectionState.NoWifi)
        assertEquals("Not reachable · Thu 8:05\u202fPM", content(withoutWifi).status)
    }

    @Test
    fun `a receiver that is off can only be switched on`() {
        val content = content(state(off(Scenes.film)))
        assertEquals("Standby", content.volume)
        assertEquals(Order.SwitchOn, content.power)
        assertFalse(content.takesVolume)
    }

    @Test
    fun `a muted receiver can be heard again`() {
        val muted = Scenes.film.run { copy(main = main.copy(muted = true)) }
        assertEquals(Order.Unmute, content(state(muted)).mute)
    }

    @Test
    fun `without values there are dashes, and a tap on power only looks`() {
        val updated = state(view = null, ConnectionState.Connecting).copy(isWanted = false, valuesAt = null)
        val content = content(updated)
        assertEquals("Living room", content.name)
        assertEquals("–", content.volume)
        assertEquals("–", content.source)
        assertEquals("", content.status)
        assertNull(content.power)
        assertNull(content.mute)
    }

    @Test
    fun `without a receiver nothing can be pressed`() {
        val content = content(AppState(VolumeState(minimum = -80f), ConnectionState.NoReceiver))
        assertEquals("No receiver", content.name)
        assertNull(content.receiver)
        assertFalse(content.takesVolume)
        assertFalse(widget(content, height = 60).find(R.id.widget_power).isEnabled)
    }

    private fun widget(content: WidgetContent, height: Int, layout: Int = R.layout.widget_small): View {
        val density = context.resources.displayMetrics.density
        val parent = FrameLayout(context)
        val view = views(context, content, layout).apply(context, parent)
        fun exactly(dp: Int) = View.MeasureSpec.makeMeasureSpec((dp * density).toInt(), View.MeasureSpec.EXACTLY)
        view.measure(exactly(320), exactly(height))
        view.layout(0, 0, view.measuredWidth, view.measuredHeight)
        return view
    }

    private fun View.find(id: Int): View = findViewById(id)

    private fun View.texts(): List<String> = when (this) {
        is TextView -> listOf(text.toString())
        is ViewGroup -> (0 until childCount).flatMap { getChildAt(it).texts() }
        else -> emptyList()
    }

    @Test
    fun `it shows as much as it has room for`() {
        val content = content(state())
        assertEquals(listOf("Living room", "40.0", "Media Player · 9:05\u202fPM"), widget(content, height = 60).texts())
        val large = listOf("Living room", "9:05\u202fPM", "40.0", "Media Player")
        assertEquals(large, widget(content, height = 150, R.layout.widget_large).texts())
    }

    @Test
    fun `every button is big enough and says what it does`() {
        val density = context.resources.displayMetrics.density
        val widget = widget(content(state()), height = 64)
        val names = mapOf(
            R.id.widget_power to "Switch off",
            R.id.widget_softer to "Softer",
            R.id.widget_louder to "Louder",
            R.id.widget_mute to "Mute"
        )
        for ((id, name) in names) {
            val button = widget.find(id)
            assertEquals(name, button.contentDescription)
            assertTrue(name, minOf(button.width, button.height) >= 48 * density)
        }
    }

    @Test
    fun `it is drawn once a second at most, and the last state always`() = runTest {
        val states = flow {
            repeat(35) {
                emit(state(connection = ConnectionState.Connecting).copy(viewAt = it.toLong()))
                delay(100)
            }
        }
        assertEquals(listOf(0L, 9L, 19L, 29L, 34L), drawn(states, until = 10_000).map { it.viewAt })
    }

    @Test
    fun `the time goes on while the receiver is connected`() = runTest {
        assertEquals(4, drawn(flowOf(state()), until = 180_500).size)
    }

    private fun TestScope.drawn(states: Flow<AppState>, until: Long): List<AppState> {
        val seen = mutableListOf<AppState>()
        backgroundScope.launch { drawnStates(states).toList(seen) }
        advanceTimeBy(until)
        return seen
    }
}
