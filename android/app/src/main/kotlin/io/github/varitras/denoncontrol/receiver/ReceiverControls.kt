package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.LevelControl
import io.github.varitras.denoncontrol.core.PlaybackTask
import io.github.varitras.denoncontrol.core.QueueEdit
import io.github.varitras.denoncontrol.core.RemoteKey
import io.github.varitras.denoncontrol.core.SettingChange
import io.github.varitras.denoncontrol.core.SettingId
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

    fun quickSelect(slot: UByte, zone: ZoneId = ZoneId.MAIN)

    fun selectSoundCategory(category: SoundCategory)

    fun selectSoundMode(choice: SoundModeChoice)

    /** `null` switches Dirac off. */
    fun selectDiracSlot(slot: UByte?)

    /** Whether bass and treble count at all. */
    fun setToneControl(isOn: Boolean)

    /** [answered] is told whether the receiver has taken it. */
    fun setLevel(control: LevelControl, decibels: Float, answered: (isTaken: Boolean) -> Unit)

    /** [channel] as in the receiver's list of speakers. */
    fun stepChannelLevel(channel: String, isUp: Boolean)

    /** [answered] is told whether the receiver has taken it. */
    fun setSetting(id: SettingId, change: SettingChange, answered: (isTaken: Boolean) -> Unit)

    /**
     * Sets one band of a curve. [reading] is that of the curves shown: once the receiver may have
     * others, it refuses. [answered] is told whether the receiver has taken it.
     */
    fun setEqualizerBand(
        reading: ULong,
        speakers: EqualizerSpeakerChoice,
        band: Int,
        tenths: Int,
        answered: (isTaken: Boolean) -> Unit
    )

    /** Sets every band of a curve to 0. */
    fun flattenEqualizer(reading: ULong, speakers: EqualizerSpeakerChoice)

    fun readEqualizerAgain()

    /** `null` ends the timer. */
    fun setSleep(minutes: Int?, zone: ZoneId = ZoneId.MAIN)

    fun playback(task: PlaybackTask)

    /** Jumps to this place of the title called [titleNumber], if it still plays; asked for once the finger has let go. */
    fun seek(titleNumber: ULong, positionMs: Long)

    /** A key of the remote control. One that is held ([isHeld]) waits for the one before to be sent. */
    fun pressRemoteKey(key: RemoteKey, isHeld: Boolean = false)

    /** The receiver's own setup menu on the TV. */
    fun setMenuOpen(isOpen: Boolean)

    /** Reads on where the known part of the queue ends. */
    fun loadMoreQueue()

    /** [revision] is that of the queue shown; on any other one the receiver is asked nothing. */
    fun editQueue(revision: ULong, edit: QueueEdit)

    /** Whether the queue is on the screen, where it says itself what became of an edit. */
    fun showQueue(isVisible: Boolean)
}
