package io.github.varitras.denoncontrol.widget

import android.content.Context
import android.content.res.Configuration
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.RemoteViews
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
            isWanted = true,
            told = view.takeIf { connection.isUp }
        )

    private fun content(state: AppState, vararg recent: String) = content(state, recent.asList())

    private fun content(state: AppState, recent: List<String>) =
        WidgetContent.of(Overview.of(state, now = EVENING), recent, context)

    private fun off(view: ReceiverView) = view.copy(main = view.main.copy(power = false))

    @Test
    fun `a connected receiver is shown with the time of now`() {
        val content = content(state())
        assertEquals("Living room", content.name)
        assertEquals("Living room · 9:05\u202fPM", content.origin)
        assertEquals("Media Player · 9:05\u202fPM", content.brief)
        assertEquals("40.0", content.volume)
        assertEquals(Order.SwitchOff, content.power)
        assertEquals(Order.Mute, content.mute)
        assertTrue(content.takesVolume)
    }

    @Test
    fun `values of before name their day and time and what is going on`() {
        val gone = state(connection = ConnectionState.Connecting).copy(isWanted = false)
        assertEquals("Living room · Thu 8:05\u202fPM", content(gone).origin)
        assertEquals("Living room · Updating… · Thu 8:05\u202fPM", content(gone.copy(isWanted = true)).origin)
        val silent = gone.copy(isUnreachable = true)
        assertEquals("Living room · Not reachable · Thu 8:05\u202fPM", content(silent).origin)
        assertEquals("Not reachable\nThu 8:05\u202fPM", content(silent).brief)
        val withoutWifi = state(connection = ConnectionState.NoWifi)
        assertEquals("Living room · Not reachable · Thu 8:05\u202fPM", content(withoutWifi).origin)
    }

    @Test
    fun `the last values stay with their time until the receiver tells what goes on, and then none of them`() {
        val unread = Scenes.nothing.run { copy(main = main.copy(volume = null)) }
        val reading = state(connection = ConnectionState.Reading).copy(told = unread)
        assertEquals("Living room · Updating… · Thu 8:05\u202fPM", content(reading).origin)
        assertEquals("Dolby Atmos", content(reading).headline)
        val onPhono = unread.copy(main = unread.main.copy(source = Scenes.film.sources.last()))
        val now = content(reading.copy(told = onPhono))
        assertEquals("Living room · 9:05\u202fPM", now.origin)
        assertEquals("Phono", now.headline)
        assertEquals("–", now.level)
        assertEquals("Phono", now.sources.single { it.isChosen }.name)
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
        assertEquals("–", content.headline)
        assertEquals(emptyList<SourceButton>(), content.sources)
        assertFalse(content.takesSource)
        assertEquals("Living room", content.origin)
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

    private val density = context.resources.displayMetrics.density

    private fun laidOut(views: RemoteViews, height: Int, context: Context = this.context): View {
        val view = views.apply(context, FrameLayout(context))
        fun exactly(dp: Int) = View.MeasureSpec.makeMeasureSpec((dp * density).toInt(), View.MeasureSpec.EXACTLY)
        view.measure(exactly(330), exactly(height))
        view.layout(0, 0, view.measuredWidth, view.measuredHeight)
        return view
    }

    private fun widget(content: WidgetContent, height: Int) = laidOut(smallViews(context, content), height)

    private fun large(content: WidgetContent, height: Int = 200, hasSources: Boolean = true) =
        laidOut(largeViews(context, content, hasSources), height)

    private fun View.find(id: Int): View = findViewById(id)

    private fun View.texts() = textViews().map { it.text.toString() }.filter(String::isNotEmpty)

    @Test
    fun `it shows as much as it has room for`() {
        val content = content(state())
        assertEquals(listOf("Living room", "40.0", "Media Player · 9:05\u202fPM"), widget(content, height = 60).texts())
        val top = listOf("Dolby Atmos", "7.1 → 7.1.4 · 4K24", "Living room · 9:05\u202fPM")
        assertEquals(top + "40.0", large(content, height = 136, hasSources = false).texts())
        val sources = listOf("CBL/SAT", "Media Player", "Game", "TV Audio")
        assertEquals(top + sources + "40.0", large(content).texts())
    }

    @Test
    fun `every button is big enough and says what it does`() {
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
    fun `a button that only looks says so, whatever it is not known of`() {
        val untold = Scenes.film.run { copy(main = main.copy(power = null, muted = null)) }
        val muted = Scenes.film.run { copy(main = main.copy(muted = true)) }
        for (draw in listOf<(WidgetContent) -> View>({ widget(it, height = 64) }, { large(it) })) {
            fun names(view: ReceiverView) = draw(content(state(view))).run {
                listOf(R.id.widget_power, R.id.widget_mute).map { find(it).contentDescription }
            }
            assertEquals(listOf("Read the present state", "Read the present state"), names(untold))
            assertEquals(listOf("Switch off", "Unmute"), names(muted))
        }
    }

    @Test
    fun `the large one names HDR only while it is that of now`() {
        assertEquals("7.1 → 7.1.4 · 4K24 HDR10", content(state().copy(hasLiveHdmi = true)).facts)
        assertEquals("7.1 → 7.1.4 · 4K24", content(state()).facts)
    }

    @Test
    fun `the large one says what plays, that nothing arrives, or that the receiver is off`() {
        fun title(view: ReceiverView) = content(state(view)).run { headline to facts }
        assertEquals("Paper Boats" to "Nora Vale", title(Scenes.music))
        assertEquals("The Evening Programme" to "Radio North", title(Scenes.station))
        assertEquals("No signal" to "", title(Scenes.playerOff))
        assertEquals("Standby" to "", title(off(Scenes.film)))
        assertEquals("–", content(state(off(Scenes.film))).level)
    }

    @Test
    fun `it offers the sources the start page of the app offers`() {
        val content = content(state(), "PHONO", "NET")
        assertEquals(listOf("CBL/SAT", "Media Player", "HEOS", "Phono"), content.sources.map { it.name })
        assertEquals("Media Player", content.sources.single { it.isChosen }.name)
        assertEquals(Order.ChooseSource("NET"), content.sources[2].order)
    }

    @Test
    fun `a source chosen at the receiver itself is among them at once`() {
        val phono = Scenes.film.run { copy(main = main.copy(source = sources.last())) }
        val content = content(state(phono), "SAT/CBL", "MPLAY", "GAME1", "TV")
        assertEquals("Phono", content.sources.single { it.isChosen }.name)
    }

    @Test
    fun `sources are locked unless the receiver is known to be on`() {
        for (power in listOf(false, null)) {
            val view = Scenes.film.run { copy(main = main.copy(power = power)) }
            val button = large(content(state(view))).find(R.id.widget_source_1)
            assertFalse("$power", button.isEnabled)
            assertFalse("$power", button.hasOnClickListeners())
            assertTrue("$power", button.alpha < 1f)
        }
        val button = large(content(state())).find(R.id.widget_source_1)
        assertTrue(button.isEnabled && button.hasOnClickListeners())
    }

    @Test
    fun `a receiver with two sources has two buttons`() {
        val two = Scenes.film.run { copy(sources = sources.take(2)) }
        val widget = large(content(state(two)))
        assertEquals(View.VISIBLE, widget.find(R.id.widget_source_2).visibility)
        assertEquals(View.GONE, widget.find(R.id.widget_source_3).visibility)
    }

    @Test
    fun `nothing is cut off in the least height, also in large type`() {
        val configuration = Configuration(context.resources.configuration).apply { fontScale = 2f }
        val largeType = context.createConfigurationContext(configuration)
        val shown = content(state().copy(hasLiveHdmi = true, isWanted = true, connection = ConnectionState.NoWifi))
        for (on in listOf(context, largeType)) {
            for ((height, hasSources) in listOf(136 to false, 196 to true)) {
                val widget = laidOut(largeViews(on, shown, hasSources), height, on)
                widget.textViews().forEach { text ->
                    val layout = text.layout
                    val room = text.height - text.paddingTop - text.paddingBottom
                    assertTrue("${text.text} is too high in $height", layout.height <= room)
                    val isShortened = (0 until layout.lineCount).any { layout.getEllipsisCount(it) > 0 }
                    assertFalse("${text.text} is shortened in $height", isShortened)
                }
            }
        }
        val widget = large(shown, height = 196)
        for (id in listOf(R.id.widget_power, R.id.widget_source_1, R.id.widget_louder)) {
            assertTrue(minOf(widget.find(id).width, widget.find(id).height) >= 48 * density)
        }
    }

    private fun View.textViews(): List<TextView> = when {
        visibility != View.VISIBLE -> emptyList()
        this is TextView -> listOf(this)
        this is ViewGroup -> (0 until childCount).flatMap { getChildAt(it).textViews() }
        else -> emptyList()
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
