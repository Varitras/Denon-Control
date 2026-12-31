package io.github.varitras.denoncontrol.quicksettings

import android.content.Context
import android.service.quicksettings.Tile
import io.github.varitras.denoncontrol.core.VolumeScale
import io.github.varitras.denoncontrol.receiver.Freshness
import io.github.varitras.denoncontrol.receiver.Order
import io.github.varitras.denoncontrol.receiver.Overview
import io.github.varitras.denoncontrol.receiver.VolumeState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

private const val LIVING_ROOM = "Living room"

@RunWith(RobolectricTestRunner::class)
class ReceiverTileTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    private fun content(overview: Overview?) = TileContent.of(overview, context)

    @Test
    fun `it says whether the receiver is on`() {
        val on = Overview(LIVING_ROOM, Freshness.Now, at = 0, isOn = true)
        assertEquals(TileContent(LIVING_ROOM, "On", Tile.STATE_ACTIVE), content(on))
        assertEquals(TileContent(LIVING_ROOM, "Off", Tile.STATE_INACTIVE), content(on.copy(isOn = false)))
    }

    @Test
    fun `it names the volume while that is the one of now`() {
        val volume = VolumeState(minimum = -80f, decibels = -25f)
        val on = Overview(LIVING_ROOM, Freshness.Now, at = 0, isOn = true, volume = volume)
        assertEquals("On · 55.0", content(on).subtitle)
        val inDecibels = volume.copy(scale = VolumeScale.DECIBELS)
        assertEquals("On · \u221225.0 dB", content(on.copy(volume = inDecibels)).subtitle)
        assertEquals("Off", content(on.copy(isOn = false)).subtitle)
        val old = content(on.copy(freshness = Freshness.Earlier)).subtitle
        assertFalse(old, "55.0" in old)
    }

    @Test
    fun `an old state has its time, and a receiver out of reach says so`() {
        val old = Overview(LIVING_ROOM, Freshness.Earlier, at = 0, isOn = true)
        assertTrue(content(old).subtitle, content(old).subtitle.startsWith("On · Thu"))
        assertEquals("Not reachable", content(old.copy(freshness = Freshness.Unreachable)).subtitle)
        assertEquals("Updating…", content(old.copy(freshness = Freshness.Updating)).subtitle)
    }

    @Test
    fun `without a receiver it cannot be pressed`() {
        val none = TileContent("Denon Control", "No receiver", Tile.STATE_UNAVAILABLE)
        assertEquals(none, content(Overview(receiver = null)))
        assertEquals(Tile.STATE_UNAVAILABLE, content(null).state)
    }

    @Test
    fun `a locked phone switches nothing before it is unlocked, and then as things are by then`() {
        var shown = Overview(LIVING_ROOM, isOn = true)
        var asked: Order? = null
        var waiting: Runnable? = null
        whenUnlocked(isLocked = true, unlock = { waiting = it }) { asked = shown.powerOrder }
        assertNull(asked)
        shown = shown.copy(isOn = false)
        waiting!!.run()
        assertEquals(Order.SwitchOn, asked)
    }

    @Test
    fun `an unlocked phone switches at once`() {
        var isDone = false
        whenUnlocked(isLocked = false, unlock = { error("nothing to unlock") }) { isDone = true }
        assertEquals(true, isDone)
    }
}
