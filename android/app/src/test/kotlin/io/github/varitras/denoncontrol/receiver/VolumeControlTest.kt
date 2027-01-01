package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.CommandOutcome
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.settings.VolumeKeys
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** How often Android repeats a held key. */
private const val KEY_REPEAT = 50L

/** When Android begins to repeat it. */
private const val KEY_REPEAT_DELAY = 500L

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class VolumeControlTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val dispatcher = StandardTestDispatcher()

    @Before
    fun setMain() = Dispatchers.setMain(dispatcher)

    @After
    fun resetMain() = Dispatchers.resetMain()

    private fun online(volume: Float = -40f, maximum: Float = 18f): ConnectionBench {
        val bench = ConnectionBench(FakeReceiverLink("Living room"), folder.root, dispatcher)
        bench.enter()
        bench.tell(volume, maximum)
        bench.link.calls.clear()
        return bench
    }

    private fun ConnectionBench.tell(volume: Float, maximum: Float = 18f) {
        link.goOnline(receiverView(volume = volume, maximum = maximum))
        settle()
    }

    private fun ConnectionBench.drag(vararg decibels: Float) {
        model.startVolumeDrag()
        decibels.forEach(model::dragVolume)
        model.endVolumeDrag()
        settle()
    }

    private fun ConnectionBench.hold(isUp: Boolean, milliseconds: Long) {
        model.pressVolumeKey(isUp, isHeld = false)
        pass(KEY_REPEAT_DELAY)
        repeat((milliseconds / KEY_REPEAT).toInt()) {
            model.pressVolumeKey(isUp, isHeld = true)
            pass(KEY_REPEAT)
        }
    }

    private val ConnectionBench.volumes get() = link.calls.filter { it.startsWith("volume") }

    @Test
    fun `touching the slider changes nothing, a drag counts from the volume shown`() {
        val bench = online()
        bench.drag()
        assertEquals(emptyList<String>(), bench.link.calls)
        bench.drag(2.1f, 1.1f)
        assertEquals(listOf("volume -38.0", "volume -37.0"), bench.volumes)
    }

    @Test
    fun `small moves add up to a step`() {
        val bench = online()
        bench.drag(0.2f, 0.2f, 0.2f)
        assertEquals(listOf("volume -39.5"), bench.volumes)
    }

    @Test
    fun `the slider shows what is wanted until the receiver has told it`() {
        val bench = online()
        val answers = mutableListOf<CompletableDeferred<CommandOutcome>>()
        bench.link.volumeAnswers = answers
        bench.model.startVolumeDrag()
        bench.model.dragVolume(4f)
        bench.model.dragVolume(4f)
        bench.settle()
        bench.tell(-36f)
        assertEquals("not the value in between", -32f, bench.volume.decibels)
        bench.model.endVolumeDrag()
        answers.first().complete(CommandOutcome.Superseded)
        bench.settle()
        assertEquals("only the newest answer counts", -32f, bench.volume.decibels)
        answers.last().complete(CommandOutcome.Confirmed)
        bench.settle()
        assertEquals("the report is still on its way", -32f, bench.volume.decibels)
        bench.tell(-32f)
        bench.tell(-30f)
        assertEquals("the knob at the receiver", -30f, bench.volume.decibels)
    }

    private fun ConnectionBench.press(): Pair<Boolean, Boolean> {
        val isTakenInApp = model.pressVolumeKey(isUp = true, isHeld = false)
        settle()
        val isTakenOnCard = model.pressVolumeKeyOverLockScreen(isUp = true)
        settle()
        return isTakenInApp to isTakenOnCard
    }

    @Test
    fun `the volume keys are the receiver's where the user wants it`() {
        val bench = online()
        assertEquals("as it comes", true to true, bench.press())
        assertEquals(VolumeSteps(80, 160), bench.state.sessionVolume)
        bench.model.setVolumeKeys(VolumeKeys.InApp)
        assertEquals(true to true, bench.press())
        assertNull("the phone's while locked and in other apps", bench.state.sessionVolume)
        bench.link.calls.clear()
        bench.model.setVolumeKeys(VolumeKeys.Never)
        assertEquals(false to false, bench.press())
        assertNull(bench.state.sessionVolume)
        assertEquals(emptyList<String>(), bench.link.calls)
        bench.model.setVolumeKeys(VolumeKeys.Always)
        assertEquals("at once", VolumeSteps(80, 160), bench.state.sessionVolume)
    }

    @Test
    fun `whose the volume keys are is known at the next start`() {
        online().run {
            model.setVolumeKeys(VolumeKeys.Never)
            settle()
        }
        assertEquals(VolumeKeys.Never, online().state.volumeKeys)
    }

    @Test
    fun `over the lock screen a receiver that takes no volume leaves the keys to the phone`() {
        val bench = online()
        bench.link.goOnline(receiverView(power = false))
        bench.settle()
        assertFalse(bench.model.pressVolumeKeyOverLockScreen(isUp = true))
    }

    private val ConnectionBench.steps get() = link.calls.filter { it.startsWith("step") }

    @Test
    fun `a key held on the lock screen steps one after the other and not a step longer`() {
        val bench = online()
        bench.link.stepTime = 120
        repeat(20) {
            bench.model.stepVolumeFromOutside(isUp = true)
            bench.pass(KEY_REPEAT)
        }
        val whileHeld = bench.steps.size
        assertTrue("$whileHeld", whileHeld in 5..8)
        bench.pass(5_000)
        assertEquals(whileHeld, bench.steps.size)
    }

    @Test
    fun `a step lost with its connection does not hold up the next one`() {
        val bench = online()
        bench.link.stepTime = 60_000
        bench.model.stepVolumeFromOutside(isUp = true)
        bench.settle()
        bench.link.report(receiverView(Connection.Connecting))
        bench.settle()
        bench.link.stepTime = 0
        bench.tell(-40f)
        bench.model.stepVolumeFromOutside(isUp = true)
        bench.settle()
        assertEquals(listOf("step up", "step up"), bench.steps)
    }

    @Test
    fun `steps from outside end at the quiet limit, also with loud allowed in the app`() {
        val bench = online(volume = -0.5f)
        bench.model.allowLoud()
        // Twice without a report in between: the second already counts from the first.
        repeat(2) {
            bench.model.stepVolumeFromOutside(isUp = true)
            bench.settle()
        }
        assertEquals(listOf("step up"), bench.steps)
        bench.tell(0f)
        bench.model.stepVolumeFromOutside(isUp = true)
        bench.settle()
        assertEquals(listOf("step up"), bench.steps)
    }

    @Test
    fun `steps from outside end at the receiver's own limit`() {
        val bench = online(volume = -20f, maximum = -20f)
        assertEquals(VolumeSteps(120, 120), VolumeSteps.of(bench.volume))
        bench.model.stepVolumeFromOutside(isUp = true)
        bench.settle()
        assertEquals(emptyList<String>(), bench.steps)
    }

    @Test
    fun `a receiver above 0 dB only gets softer from outside`() {
        val bench = online(volume = 5f)
        bench.model.stepVolumeFromOutside(isUp = true)
        bench.model.stepVolumeFromOutside(isUp = false)
        bench.settle()
        assertEquals(listOf("step down"), bench.steps)
    }

    private fun ConnectionBench.slideTo(decibels: Float) {
        model.slideVolumeFromOutside(((decibels - volume.minimum) / volume.step).toInt())
        settle()
    }

    private val ConnectionBench.set get() = link.calls.filter { it.startsWith("volume") }

    @Test
    fun `a finger on Android's slider makes it softer at once`() {
        val bench = online(volume = -40f)
        bench.slideTo(-70f)
        assertEquals(listOf("volume -70.0"), bench.set)
    }

    /** Android sends several places for one drag, and a tap anywhere on the slider jumps there. */
    @Test
    fun `one movement on that slider is no more than 5 dB louder`() {
        val bench = online(volume = -40f)
        for (place in listOf(-38f, -20f, 0f)) {
            bench.slideTo(place)
            bench.tell(bench.volume.decibels ?: -40f)
            bench.pass(200)
        }
        assertEquals(listOf("volume -38.0", "volume -35.0"), bench.set)
        bench.pass(1_500)
        bench.slideTo(0f)
        assertEquals("volume -30.0", bench.set.last())
    }

    /** One movement: to -70 dB, then a tap at the top end after [pause]. */
    private fun loudestAfterSofter(pause: Long, between: ConnectionBench.() -> Unit): String {
        val bench = online(volume = -10f, maximum = 0f)
        bench.slideTo(-70f)
        bench.between()
        bench.pass(pause)
        bench.slideTo(0f)
        return bench.set.last()
    }

    @Test
    fun `down and up again in one movement ends 5 dB above the lowest place`() {
        for (pause in listOf(200L, 500L, 999L, 1_000L, 1_500L)) {
            assertEquals("$pause", "volume -65.0", loudestAfterSofter(pause) { tell(-70f, maximum = 0f) })
        }
    }

    @Test
    fun `what was asked for counts before the receiver has answered`() {
        val bench = online(volume = -10f)
        bench.link.volumeAnswers = mutableListOf()
        bench.slideTo(-70f)
        bench.slideTo(0f)
        assertEquals(listOf("volume -70.0", "volume -65.0"), bench.set)
    }

    /** More than a second later the first 5 dB are still only asked for. */
    @Test
    fun `a volume not reached yet is no start for 5 dB more`() {
        val bench = online(volume = -40f)
        bench.link.volumeAnswers = mutableListOf()
        bench.slideTo(0f)
        bench.pass(1_500)
        bench.slideTo(0f)
        assertEquals(listOf("volume -35.0"), bench.set)
    }

    @Test
    fun `made softer elsewhere the movement ends lower, made louder elsewhere no higher`() {
        val bench = online(volume = -40f)
        bench.slideTo(-38f)
        bench.tell(-55f)
        bench.pass(200)
        bench.slideTo(0f)
        assertEquals("volume -50.0", bench.set.last())
        bench.tell(-50f)
        bench.tell(-20f)
        bench.pass(200)
        bench.slideTo(0f)
        assertEquals("volume -50.0", bench.set.last())
    }

    @Test
    fun `after a lost connection, standby or a change of receiver a movement begins anew`() {
        val breaks = mapOf<String, ConnectionBench.() -> Unit>(
            "connection" to { link.report(receiverView(Connection.Waiting(1_000u))) },
            "standby" to { link.goOnline(receiverView(power = false)) },
            "receiver" to { model.choose(if (state.receiver == "Cinema") "Living room" else "Cinema") }
        )
        for ((name, interrupt) in breaks) {
            val bench = online(volume = -10f)
            bench.link.saved += bench.link.saved.single().copy(name = "Cinema")
            bench.slideTo(-12f)
            bench.interrupt()
            bench.settle()
            bench.tell(-60f)
            bench.slideTo(0f)
            assertEquals(name, "volume -55.0", bench.set.last())
            bench.link.calls.clear()
            bench.interrupt()
            bench.settle()
            bench.tell(-30f)
            bench.slideTo(0f)
            assertEquals("$name, louder now", "volume -25.0", bench.set.last())
        }
    }

    @Test
    fun `that slider ends at the quiet limit, also with loud allowed in the app`() {
        val bench = online(volume = -2f)
        bench.model.allowLoud()
        bench.slideTo(10f)
        assertEquals(listOf("volume 0.0"), bench.set)
    }

    @Test
    fun `that slider moves nothing in standby`() {
        val bench = online()
        bench.link.report(receiverView().run { copy(main = main.copy(power = false)) })
        bench.settle()
        bench.slideTo(-70f)
        assertEquals(emptyList<String>(), bench.set)
    }

    @Test
    fun `a volume the receiver did not take goes back to its own`() {
        val bench = online()
        bench.link.outcome = CommandOutcome.NotConfirmed
        bench.drag(5f)
        assertEquals(-40f, bench.volume.decibels)
        assertEquals(Notice.Command(CommandOutcome.NotConfirmed), bench.state.notice)
    }

    @Test
    fun `a confirmed volume the receiver then sets otherwise does not stay`() {
        val bench = online()
        bench.drag(5f)
        assertEquals(-35f, bench.volume.decibels)
        bench.pass(1_000)
        assertEquals(-40f, bench.volume.decibels)
    }

    @Test
    fun `a drag stops at 0 dB and goes on once loud is allowed`() {
        val bench = online(volume = -2f)
        assertFalse(bench.volume.offersLoud)
        bench.drag(8f)
        assertEquals(listOf("volume 0.0"), bench.volumes)
        bench.tell(0f)
        assertTrue(bench.volume.offersLoud)
        bench.model.allowLoud()
        assertFalse(bench.volume.offersLoud)
        assertTrue(bench.link.isLoud)
        bench.drag(30f)
        assertEquals("volume 18.0", bench.volumes.last())
    }

    @Test
    fun `no permission is offered where the receiver's own limit is lower`() {
        val bench = online(volume = -12f, maximum = -10f)
        bench.drag(8f)
        assertEquals(listOf("volume -10.0"), bench.volumes)
        assertFalse(bench.volume.offersLoud)
        val atMaximum = online(volume = 0f, maximum = 0f)
        assertTrue(atMaximum.volume.canSet)
        assertFalse(atMaximum.volume.offersLoud)
    }

    @Test
    fun `a receiver set louder at its knob does not jump when touched`() {
        val bench = online(volume = 4f)
        bench.drag(1f)
        bench.drag(-3f)
        assertEquals(emptyList<String>(), bench.volumes)
        assertEquals(4f, bench.volume.decibels)
        bench.drag(-5f)
        assertEquals(listOf("volume -1.0"), bench.volumes)
    }

    @Test
    fun `loud ends when the app is left`() {
        val bench = online()
        bench.model.allowLoud()
        bench.model.leave()
        assertFalse(bench.link.isLoud)
    }

    @Test
    fun `loud ends when the connection is lost`() {
        val bench = online(volume = 0f)
        bench.model.allowLoud()
        bench.link.report(receiverView(Connection.Waiting(1_000u)))
        bench.settle()
        assertFalse(bench.link.isLoud)
        bench.tell(0f)
        assertTrue(bench.volume.offersLoud)
    }

    @Test
    fun `loud ends with another receiver`() {
        val bench = online(volume = 0f)
        bench.link.saved += bench.link.saved.single().copy(name = "Cinema")
        bench.model.allowLoud()
        bench.model.choose("Cinema")
        bench.settle()
        bench.tell(0f)
        assertTrue(bench.volume.offersLoud)
    }

    @Test
    fun `a pressed key is one step of the receiver`() {
        val bench = online()
        assertTrue(bench.model.pressVolumeKey(isUp = true, isHeld = false))
        assertTrue(bench.model.pressVolumeKey(isUp = false, isHeld = false))
        bench.settle()
        assertEquals(listOf("step up", "step down"), bench.link.calls)
    }

    @Test
    fun `a key pressed at the end of the scale sends nothing`() {
        val bench = online(volume = 0f)
        assertTrue(bench.model.pressVolumeKey(isUp = true, isHeld = false))
        bench.tell(-80f)
        assertTrue(bench.model.pressVolumeKey(isUp = false, isHeld = false))
        bench.settle()
        assertEquals(emptyList<String>(), bench.link.calls)
    }

    @Test
    fun `a held key sends four values a second, 1 dB apart`() {
        val bench = online()
        bench.link.tellsVolume = true
        bench.hold(isUp = true, milliseconds = 1_000)
        assertEquals(
            listOf("step up", "volume -39.0", "volume -38.0", "volume -37.0", "volume -36.0"),
            bench.link.calls
        )
    }

    @Test
    fun `a held key stops at 0 dB`() {
        val bench = online(volume = -1.5f)
        bench.link.tellsVolume = true
        bench.hold(isUp = true, milliseconds = 2_000)
        assertEquals(listOf("volume -0.5", "volume 0.0"), bench.volumes)
        assertTrue(bench.volume.offersLoud)
    }

    @Test
    fun `without a volume to set the keys stay with the phone`() {
        val bench = ConnectionBench(FakeReceiverLink("Living room"), folder.root, dispatcher)
        val press = { bench.model.pressVolumeKey(isUp = true, isHeld = false) }
        bench.enter()
        assertFalse("not connected", press())
        for (view in listOf(
            receiverView(Connection.Reading, takesCommands = false),
            receiverView(Connection.Reading, volume = null),
            receiverView(power = false),
            receiverView(Connection.Waiting(1_000u))
        )) {
            bench.link.report(view)
            bench.settle()
            assertFalse(view.toString(), press())
        }
        bench.link.report(receiverView(Connection.Reading))
        bench.settle()
        assertTrue("while the rest is read", press())
    }

    @Test
    fun `an unread volume is not shown as one`() {
        val bench = ConnectionBench(FakeReceiverLink("Living room"), folder.root, dispatcher)
        bench.enter()
        assertNull(bench.volume.decibels)
        bench.drag(5f)
        assertEquals(emptyList<String>(), bench.volumes)
    }
}
