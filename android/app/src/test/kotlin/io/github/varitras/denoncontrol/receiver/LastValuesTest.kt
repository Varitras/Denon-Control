package io.github.varitras.denoncontrol.receiver

import io.github.varitras.denoncontrol.core.BlockReason
import io.github.varitras.denoncontrol.core.ChannelLevelView
import io.github.varitras.denoncontrol.core.Connection
import io.github.varitras.denoncontrol.core.CurvesState
import io.github.varitras.denoncontrol.core.DiracActive
import io.github.varitras.denoncontrol.core.DiracChoice
import io.github.varitras.denoncontrol.core.EqualizerCurveView
import io.github.varitras.denoncontrol.core.EqualizerSpeakerChoice
import io.github.varitras.denoncontrol.core.EqualizerView
import io.github.varitras.denoncontrol.core.GridCellView
import io.github.varitras.denoncontrol.core.Reading
import io.github.varitras.denoncontrol.core.RoomCorrection
import io.github.varitras.denoncontrol.core.SettingId
import io.github.varitras.denoncontrol.core.SettingOption
import io.github.varitras.denoncontrol.core.SettingUnit
import io.github.varitras.denoncontrol.core.SettingValue
import io.github.varitras.denoncontrol.core.SettingView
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
            volumeScale = null,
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
    fun `channels that are only counted do not leave those of the film before`() {
        val film = Scenes.film.copy(connection = Connection.Reading)
        val music = film.copy(signal = film.signal.copy(channelsIn = value("2.0"), arriving = emptyList()))
        assertEquals(emptyList<GridCellView>(), music.completedFrom(film).signal.arriving)
        val unread = film.copy(signal = empty.signal)
        assertEquals(film.signal.arriving, unread.completedFrom(film).signal.arriving)
        assertEquals(film.signal.speakers, unread.completedFrom(film).signal.speakers)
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
    fun `a volume that can be set does not stand beside the mute of before`() {
        val muted = before.copy(main = before.main.copy(muted = true))
        assertEquals(true, empty.completedFrom(muted).main.muted)
        val now = empty.copy(main = empty.main.copy(power = true, volume = -20f, takesCommands = true))
        assertEquals(null, now.completedFrom(muted).main.muted)
    }

    @Test
    fun `a source whose name is still to come has the one of before`() {
        val nameless = before.main.source!!.copy(name = "MPLAY")
        val now = empty.copy(main = empty.main.copy(source = nameless))
        assertEquals(before.main.source, now.completedFrom(before).main.source)
        val other = nameless.copy(token = "DVD", name = "DVD")
        val changed = empty.copy(main = empty.main.copy(source = other))
        assertEquals(other, changed.completedFrom(before).main.source)
    }

    @Test
    fun `a source chosen meanwhile has the name it had in the list`() {
        val phono = Scenes.film.sources.last()
        val now = empty.copy(main = empty.main.copy(source = phono.copy(name = phono.token)))
        assertEquals("Phono", now.completedFrom(Scenes.film).main.source?.name)
    }

    @Test
    fun `what is only written as before says nothing else of before`() {
        val named = empty.copy(main = empty.main.copy(source = before.main.source!!.copy(name = "MPLAY")))
        val expected = named.copy(
            volumeScale = VolumeScale.DECIBELS,
            main = named.main.copy(source = before.main.source)
        )
        assertEquals(expected, named.writtenAs(before))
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

    /** The HDR of yesterday's film stood there like that of now until HDMI was read. */
    @Test
    fun `once everything can be controlled no old signal stands among the values of now`() {
        val television = before.main.source!!.copy(token = "TV", name = "TV Audio")
        val now = empty.copy(
            connection = Connection.Online,
            main = before.main.copy(source = television, sleep = SleepView.Unknown),
            signal = empty.signal.copy(format = value("PCM"))
        )
        val last = before.copy(
            main = before.main.copy(sleep = SleepView.Minutes(30u)),
            playing = song("Slow River"),
            televisions = Scenes.film.televisions
        )
        val shown = now.completedFrom(last)
        assertEquals(now.signal, shown.signal)
        assertEquals(now.main, shown.main)
        assertEquals(now.sound, shown.sound)
        assertEquals(null, shown.playing)
        assertEquals("they do not depend on the signal", last.televisions, shown.televisions)
    }

    @Test
    fun `names that are told late do not disappear meanwhile`() {
        fun dirac(name: String?, active: DiracActive) =
            RoomCorrection.Dirac(listOf(DiracChoice(1u, name, hasFilter = true)), active)
        val last = before.copy(sound = before.sound.copy(room = dirac("Sofa", DiracActive.Slot(1u))))
        val now = last.copy(sound = last.sound.copy(mode = "DOLBY SURROUND", room = dirac(null, DiracActive.Unknown)))
        assertEquals(last.sound, now.copy(connection = Connection.Reading).completedFrom(last).sound)
        val untold = last.sound.copy(room = dirac("Sofa", DiracActive.Unknown))
        assertEquals("the slot may be another one by now", untold, now.completedFrom(last).sound)
        val other = now.copy(sound = now.sound.copy(mode = "STEREO", room = dirac("Chair", DiracActive.Off)))
        assertEquals(other.sound, other.completedFrom(last).sound)
    }

    private fun switch(id: SettingId, isOn: Boolean?, block: BlockReason? = null) =
        SettingView(id, SettingValue.Switch(isOn), block)

    private fun dimmer(chosen: SettingOption?, block: BlockReason? = null) = SettingView(
        SettingId.DIMMER,
        SettingValue.Choice(listOf(SettingOption.Bright, SettingOption.Dark), chosen),
        block
    )

    private fun delay(value: Int?, block: BlockReason? = null) = SettingView(
        SettingId.AUDIO_DELAY,
        SettingValue.Number(value, minimum = 0, maximum = 500, step = 1, unit = SettingUnit.MILLISECONDS),
        block
    )

    @Test
    fun `settings of before stand locked until the model is known`() {
        val last = before.copy(settings = listOf(switch(SettingId.DYNAMIC_EQ, true), delay(40)))
        val offline = BlockReason.OFFLINE
        val unread = empty.copy(settings = SettingId.entries.map { switch(it, null, offline) })
        val locked = listOf(switch(SettingId.DYNAMIC_EQ, true, offline), delay(40, offline))
        assertEquals(locked, unread.completedFrom(last).settings)
    }

    @Test
    fun `each setting keeps its last value until it is read again`() {
        val offline = BlockReason.OFFLINE
        val last = before.copy(
            settings = listOf(switch(SettingId.DYNAMIC_EQ, true), delay(40), dimmer(SettingOption.Dark))
        )
        val now = empty.copy(
            model = before.model,
            settings = listOf(
                switch(SettingId.DYNAMIC_EQ, false, offline),
                delay(null, offline),
                dimmer(null, offline),
                switch(SettingId.CINEMA_EQ, null, offline)
            )
        )
        val shown = listOf(
            switch(SettingId.DYNAMIC_EQ, false, offline),
            delay(40, offline),
            dimmer(SettingOption.Dark, offline)
        )
        assertEquals("this receiver has no Cinema EQ", shown, now.completedFrom(last).settings)
        val online = now.copy(connection = Connection.Online)
        assertEquals("only what is new", online.settings, online.completedFrom(last).settings)
        assertEquals("for the next start", shown, online.filledFrom(last).settings)
        assertEquals("nothing known of before", now.settings, now.completedFrom(before).settings)
    }

    @Test
    fun `what the receiver offered last counts until it says it again`() {
        fun imax(isOffered: Boolean?, block: BlockReason? = null) =
            switch(SettingId.IMAX, true, block).copy(isOffered = isOffered)
        for (offered in listOf(true, false)) {
            val last = before.copy(settings = listOf(imax(offered)))
            val offline = imax(null, BlockReason.OFFLINE)
            val unread = imax(null, BlockReason.NOT_READ_YET)
            val reading = empty.copy(model = before.model, settings = listOf(offline))
            val online = reading.copy(connection = Connection.Online, settings = listOf(unread))
            for (now in listOf(empty.copy(settings = listOf(offline)), reading, online)) {
                val kept = now.filledFrom(last)
                assertEquals(offered, now.completedFrom(last).settings.single().isOffered)
                assertEquals(offered, kept.settings.single().isOffered)
                assertEquals(offered, now.completedFrom(kept).settings.single().isOffered)
            }
            val told = online.copy(settings = listOf(imax(!offered)))
            assertEquals(!offered, told.completedFrom(last).settings.single().isOffered)
        }
    }

    @Test
    fun `channel levels keep their last value by their name`() {
        fun row(channel: String, value: Float?, block: BlockReason? = null) =
            ChannelLevelView(channel, level(value, block, step = 0.5f))
        val last = before.copy(sound = before.sound.copy(channels = listOf(row("FL", 1f), row("C", 2f))))
        val offline = BlockReason.OFFLINE
        fun shown(vararg rows: ChannelLevelView): List<ChannelLevelView> {
            val sound = before.sound.copy(channels = rows.toList())
            return empty.copy(model = before.model, sound = sound).completedFrom(last).sound.channels
        }
        assertEquals(listOf(row("FL", 1f, offline), row("C", 2f, offline)), shown())
        val stereo = shown(row("FR", null, offline), row("FL", null, offline))
        assertEquals(listOf(row("FR", null, offline), row("FL", 1f, offline)), stereo)
    }

    @Test
    fun `the curves of before stand locked until they are read again`() {
        val flat = EqualizerCurveView(EqualizerSpeakerChoice.All, bands = List(9) { 0 }, differs = false)
        val equalizer = EqualizerView(
            state = CurvesState.READ,
            reading = 3u,
            bandHertz = emptyList(),
            minimum = -200,
            maximum = 60,
            step = 5,
            curves = listOf(flat),
            block = null
        )
        val last = before.copy(equalizer = equalizer)
        val locked = equalizer.copy(state = CurvesState.NOT_READ, block = BlockReason.OFFLINE)
        assertEquals(locked, empty.completedFrom(last).equalizer)
        val unread = locked.copy(reading = 4u, curves = emptyList())
        val now = empty.copy(model = before.model, equalizer = unread)
        assertEquals(unread.copy(curves = listOf(flat)), now.completedFrom(last).equalizer)
        val online = now.copy(connection = Connection.Online)
        assertEquals(unread, online.completedFrom(last).equalizer)
        assertEquals("another model", null, now.copy(equalizer = null).completedFrom(last).equalizer)
    }

    @Test
    fun `another sound mode leaves the old list without a mark, and no old signal`() {
        val film = Scenes.film
        val now = film.copy(
            connection = Connection.Online,
            main = film.main.copy(quickSelect = null),
            sound = film.sound.copy(mode = "STEREO", category = null, menu = emptyList()),
            signal = film.signal.copy(hdr = VideoValue(Reading.Unknown, Reading.Unknown, isConverted = false))
        )
        val kept = now.filledFrom(film)
        assertEquals("STEREO" to null, kept.sound.mode to kept.sound.category)
        assertEquals(film.sound.menu.map { it.copy(active = false) }, kept.sound.menu)
        assertEquals(now.signal, kept.signal)
        assertEquals("none is in use", null, kept.main.quickSelect)
    }
}
