package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.DiracChoice
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SignalKind
import io.github.varitras.denoncontrol.core.SleepView
import io.github.varitras.denoncontrol.core.VideoValue
import io.github.varitras.denoncontrol.core.VolumeScale
import org.junit.Assert.assertEquals
import org.junit.Test

class LastValuesTest {
    private val before = receiverView().copy(volumeScale = VolumeScale.DECIBELS)

    /** As the library reports a connection that has read nothing yet. */
    private val empty = run {
        val unknown = VideoValue(Reading.Unknown, Reading.Unknown, isConverted = false)
        before.copy(
            connection = Connection.Reading,
            model = null,
            volumeScale = VolumeScale.ABSOLUTE,
            main = before.main.copy(
                power = null,
                volume = null,
                maximum = 18f,
                fixedVolume = null,
                muted = null,
                source = null,
                sleep = SleepView.Unknown,
                takesCommands = false
            ),
            sources = emptyList(),
            sound = before.sound.copy(mode = null, room = RoomCorrection.Unknown),
            signal = before.signal.copy(
                format = Reading.Unknown,
                sampleRate = Reading.Unknown,
                layout = Reading.Unknown,
                channelsIn = Reading.Unknown,
                channelsOut = Reading.Unknown,
                resolution = unknown,
                hdr = unknown,
                colourSpace = unknown,
                colourDepth = unknown,
                colorimetry = unknown,
                kind = SignalKind.UNKNOWN
            ),
            hasDirac = false
        )
    }

    @Test
    fun `a connection that has read nothing shows the last values and takes no commands`() {
        val expected = before.copy(connection = Connection.Reading, main = before.main.copy(takesCommands = false))
        assertEquals(expected, empty.completedFrom(before))
    }

    @Test
    fun `what was read again replaces the last value, also when it is no signal`() {
        val now = empty.copy(
            volumeScale = VolumeScale.ABSOLUTE,
            main = empty.main.copy(volume = -20f, maximum = 0f),
            signal = empty.signal.copy(
                format = value("PCM"),
                resolution = VideoValue(Reading.NoSignal, Reading.NoSignal, isConverted = false)
            )
        )
        val shown = now.completedFrom(before)
        assertEquals(-20f, shown.main.volume)
        assertEquals(0f, shown.main.maximum)
        assertEquals(VolumeScale.ABSOLUTE, shown.volumeScale)
        assertEquals(value("PCM"), shown.signal.format)
        assertEquals(now.signal.resolution, shown.signal.resolution)
        assertEquals(before.signal.sampleRate, shown.signal.sampleRate)
    }

    @Test
    fun `a title is kept until the receiver names another source`() {
        val playing = before.copy(playing = song("Slow River"))
        assertEquals("Slow River", empty.completedFrom(playing).playing?.title)
        val sameSource = empty.copy(main = empty.main.copy(source = before.main.source))
        assertEquals("Slow River", sameSource.completedFrom(playing).playing?.title)
        val television = before.main.source!!.copy(token = "TV", name = "TV Audio")
        val otherSource = empty.copy(main = empty.main.copy(source = television))
        assertEquals(null, otherSource.completedFrom(playing).playing)
    }

    @Test
    fun `names that are told late do not disappear meanwhile`() {
        fun dirac(name: String?, active: DiracActive) =
            RoomCorrection.Dirac(listOf(DiracChoice(1u, name, hasFilter = true)), active)
        val last = before.copy(sound = before.sound.copy(room = dirac("Sofa", DiracActive.Slot(1u))))
        val now = last.copy(sound = last.sound.copy(mode = "DOLBY SURROUND", room = dirac(null, DiracActive.Unknown)))
        assertEquals(last.sound, now.completedFrom(last).sound)
        val other = now.copy(sound = now.sound.copy(mode = "STEREO", room = dirac("Chair", DiracActive.Off)))
        assertEquals(other.sound, other.completedFrom(last).sound)
    }
}
