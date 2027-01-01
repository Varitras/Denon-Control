package io.github.varitras.denoncontrol.receiver

import kotlin.math.roundToInt

/** The volume the way Android's own volume display counts it, in steps above the lowest. */
data class VolumeSteps(val current: Int, val maximum: Int) {
    companion object {
        /** `null` while the receiver takes no volume. One louder than allowed stands at the end of the display. */
        fun of(volume: VolumeState): VolumeSteps? {
            val decibels = volume.decibels?.takeIf { volume.canSet } ?: return null
            val maximum = stepsTo(volume.quietMaximum, volume)
            return VolumeSteps(stepsTo(decibels, volume).coerceIn(0, maximum), maximum)
        }

        private fun stepsTo(decibels: Float, volume: VolumeState) =
            ((decibels - volume.minimum) / volume.step).roundToInt()
    }
}
