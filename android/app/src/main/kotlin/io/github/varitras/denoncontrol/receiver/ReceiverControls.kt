package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.LevelControl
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

    /** Whether bass and treble count at all. */
    fun setToneControl(isOn: Boolean)

    fun setLevel(control: LevelControl, decibels: Float)

    fun stepLevel(control: LevelControl, isUp: Boolean)

    /** [value] as the receiver library counts it, from 0 for off. */
    fun setDialogueEnhancer(value: UByte)

    /** `null` ends the timer. */
    fun setSleep(minutes: Int?)

    fun playback(task: PlaybackTask)

    /** Reads on where the known part of the queue ends. */
    fun loadMoreQueue()
}
