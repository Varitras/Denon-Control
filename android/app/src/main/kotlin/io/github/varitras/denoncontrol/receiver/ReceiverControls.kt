package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.SoundCategory
import io.github.varitras.denoncontrol.core.SoundModeChoice
import io.github.varitras.denoncontrol.core.ZoneId

/** What the user can ask a receiver for, besides the volume of the main zone. */
interface ReceiverControls {
    fun setPower(isOn: Boolean, zone: ZoneId = ZoneId.MAIN)

    fun setMuted(isMuted: Boolean, zone: ZoneId = ZoneId.MAIN)

    fun stepVolume(isUp: Boolean, zone: ZoneId)

    /** [token] as in the receiver's list of sources. */
    fun selectSource(token: String, zone: ZoneId = ZoneId.MAIN)

    fun quickSelect(slot: UByte)

    fun selectSoundCategory(category: SoundCategory)

    fun selectSoundMode(choice: SoundModeChoice)

    /** `null` switches Dirac off. */
    fun selectDiracSlot(slot: UByte?)

    /** `null` ends the timer. */
    fun setSleep(minutes: Int?)

    fun playback(task: PlaybackTask)
}
