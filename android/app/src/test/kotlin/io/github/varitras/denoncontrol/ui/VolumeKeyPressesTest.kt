package io.github.varitras.denoncontrol.ui

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private const val UP = KeyEvent.KEYCODE_VOLUME_UP
private const val DOWN = KeyEvent.KEYCODE_VOLUME_DOWN

/** A key held while its owner changes must not end with the other one: Android would show its slider, or never hear it. */
class VolumeKeyPressesTest {
    private var isReceivers = true
    private val pressed = mutableListOf<Boolean>()
    private val keys = VolumeKeyPresses { isUp, _ -> isReceivers.also { if (it) pressed += isUp } }

    @Test
    fun `a key of the receiver stays with it until it is let go`() {
        assertTrue(keys.down(UP, isHeld = false))
        isReceivers = false
        assertTrue("not for the phone in the middle", keys.down(UP, isHeld = true))
        assertTrue(keys.up(UP))
        assertEquals("but the receiver gets no more of it", listOf(true), pressed)
        assertFalse("the next one is the phone's", keys.down(UP, isHeld = false))
        assertFalse(keys.up(UP))
    }

    @Test
    fun `a key of the phone stays with it until it is let go`() {
        isReceivers = false
        assertFalse(keys.down(DOWN, isHeld = false))
        isReceivers = true
        assertFalse(keys.down(DOWN, isHeld = true))
        assertFalse(keys.up(DOWN))
        assertTrue(keys.down(DOWN, isHeld = false))
        assertEquals(listOf(false), pressed)
    }

    @Test
    fun `other keys are never taken`() {
        assertFalse(keys.down(KeyEvent.KEYCODE_BACK, isHeld = false))
        assertFalse(keys.up(KeyEvent.KEYCODE_BACK))
        assertEquals(emptyList<Boolean>(), pressed)
    }
}
