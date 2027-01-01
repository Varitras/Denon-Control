package io.github.varitras.denoncontrol.receiver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class VolumeStepsTest {
    private val volume = VolumeState(minimum = -80f, quiet = 0f, decibels = -40f, canSet = true)

    @Test
    fun `half a decibel is one step`() {
        assertEquals(VolumeSteps(current = 80, maximum = 160), VolumeSteps.of(volume))
        assertEquals(81, VolumeSteps.of(volume.copy(decibels = -39.5f))?.current)
    }

    @Test
    fun `the display ends at the lower limit`() {
        assertEquals(VolumeSteps(80, 120), VolumeSteps.of(volume.copy(quietMaximum = -20f)))
    }

    @Test
    fun `a receiver above 0 dB stands at the end`() {
        assertEquals(VolumeSteps(160, 160), VolumeSteps.of(volume.copy(decibels = 5f)))
    }

    @Test
    fun `no steps while the receiver takes no volume`() {
        assertNull(VolumeSteps.of(volume.copy(canSet = false)))
        assertNull(VolumeSteps.of(volume.copy(decibels = null)))
    }
}
